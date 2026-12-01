#!/usr/bin/env bash
# Build and (re)start the sync server on the home Docker host (Proxmox CT 102), and optionally
# publish an Android APK for download.
#
#   server/deploy.sh                      rebuild the image and restart the container
#   server/deploy.sh --apk app.apk 7 1.0  also publish app.apk as version code 7, name 1.0
#
# The settings (Google clients, allowed emails) live in /mnt/docker-volumes/sticky/sticky.env on
# the host and are never in this repo.
set -euo pipefail
cd "$(dirname "$0")/.."
HOST=root@192.168.68.11
KEY=~/.ssh/id_ed25519_proxmox
SSH="ssh -o BatchMode=yes -i $KEY $HOST"

if [[ "${1:-}" == "--apk" ]]; then
  apk="$2"; code="$3"; name="$4"
  file="sticky-$code.apk"
  sum=$(sha256sum "$apk" | cut -d' ' -f1)
  printf '{"versionCode":%s,"versionName":"%s","file":"%s","sha256":"%s"}\n' "$code" "$name" "$file" "$sum" > /tmp/sticky-latest.json
  cat "$apk" | $SSH "cat > /tmp/$file && pct exec 102 -- mkdir -p /mnt/docker-volumes/sticky/app/android && pct push 102 /tmp/$file /mnt/docker-volumes/sticky/app/android/$file && rm /tmp/$file"
  cat /tmp/sticky-latest.json | $SSH "cat > /tmp/sticky-latest.json && pct push 102 /tmp/sticky-latest.json /mnt/docker-volumes/sticky/app/android/latest.json && rm /tmp/sticky-latest.json"
  echo "published $file ($name)"
  exit 0
fi

tar czf - server/Cargo.toml server/Cargo.lock server/src server/Dockerfile src/parse.rs src/repeat.rs |
  $SSH "cat > /tmp/sticky-server.tgz && pct exec 102 -- rm -rf /root/sticky-server && pct exec 102 -- mkdir -p /root/sticky-server && pct push 102 /tmp/sticky-server.tgz /root/sticky-server/src.tgz && rm /tmp/sticky-server.tgz"
$SSH 'pct exec 102 -- bash -s' <<'EOF'
set -e
cd /root/sticky-server && tar xzf src.tgz
docker build -q -t sticky-server:latest -f server/Dockerfile . >/dev/null
docker rm -f sticky-server >/dev/null 2>&1 || true
docker run -d --name sticky-server --restart unless-stopped -p 8096:8096 \
  -v /mnt/docker-volumes/sticky:/data --env-file /mnt/docker-volumes/sticky/sticky.env \
  --log-opt max-size=10m --log-opt max-file=3 sticky-server:latest >/dev/null
sleep 2
curl -fsS localhost:8096/health && echo " sticky-server up"
EOF
