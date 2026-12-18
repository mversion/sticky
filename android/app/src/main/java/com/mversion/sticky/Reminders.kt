package com.mversion.sticky

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import java.time.OffsetDateTime

/** Reminders as phone notifications, with Done and Snooze, at the item's time. */
object Reminders {
    const val CHANNEL = "reminders"
    private const val EXTRA_ID = "id"

    fun channel(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Sticky reminders when they're due"
                enableVibration(true)
            })
        }
    }

    private fun alarmIntent(context: Context, id: Long) = PendingIntent.getBroadcast(
        context, id.toInt(), Intent(context, AlarmReceiver::class.java).putExtra(EXTRA_ID, id),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    /** Set an alarm for every item with a reminder coming up; drop the rest. */
    fun schedule(context: Context) {
        val am = context.getSystemService(AlarmManager::class.java)
        val prefs = context.getSharedPreferences("alarms", Context.MODE_PRIVATE)
        val before = prefs.getStringSet("ids", emptySet())!!.mapNotNull { it.toLongOrNull() }.toSet()
        val now = System.currentTimeMillis()
        val want = mutableMapOf<Long, Long>()
        for (i in Store.load().items) {
            val at = i.alarmAt() ?: continue
            // a missed one (phone off) still comes, straight away
            want[i.id] = maxOf(at.toInstant().toEpochMilli(), now + 1000)
        }
        for (id in before - want.keys) am.cancel(alarmIntent(context, id))
        val exact = Build.VERSION.SDK_INT < Build.VERSION_CODES.S || am.canScheduleExactAlarms()
        for ((id, at) in want) {
            val pi = alarmIntent(context, id)
            if (exact) am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi)
            else am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi)
        }
        prefs.edit().putStringSet("ids", want.keys.map { it.toString() }.toSet()).apply()
    }

    fun show(context: Context, item: Item) {
        channel(context)
        val id = item.id
        fun action(what: String) = PendingIntent.getBroadcast(
            context, (id * 10 + what.length).toInt(),
            Intent(context, ActionReceiver::class.java).setAction(what).putExtra(EXTRA_ID, id),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val open = PendingIntent.getActivity(
            context, id.toInt(), Intent(context, MainActivity::class.java).putExtra("edit", id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val sub = listOfNotNull(item.due?.let { Actions.describe(it, item.allDay) }, Md.plain(item.notes).lineSequence().firstOrNull()?.takeIf { it.isNotBlank() }).joinToString(" · ")
        val n = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_note)
            .setColor(0xFFFFC83D.toInt())
            .setContentTitle(item.text)
            .setContentText(sub)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(open)
            .setAutoCancel(true)
            .addAction(0, if (item.repeat != null) "Done (next time)" else "Done", action("done"))
            .addAction(0, "Snooze 10 min", action("snooze"))
            .build()
        try {
            NotificationManagerCompat.from(context).notify(id.toInt(), n)
        } catch (e: SecurityException) {
            // notifications not allowed; the item still shows as due in the app
        }
    }

    fun idOf(intent: Intent) = intent.getLongExtra(EXTRA_ID, -1)
}

/** An item's reminder time came. */
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        StickyApp.ready(context)
        val id = Reminders.idOf(intent)
        val item = Store.load().get(id) ?: return
        val at = item.alarmAt() ?: return
        // moved later since the alarm was set
        if (at.isAfter(OffsetDateTime.now().plusMinutes(1))) {
            Reminders.schedule(context)
            return
        }
        Reminders.show(context, item)
        Actions.fired(id)
    }
}

/** Done or Snooze on a notification. */
class ActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        StickyApp.ready(context)
        val id = Reminders.idOf(intent)
        NotificationManagerCompat.from(context).cancel(id.toInt())
        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            try {
                when (intent.action) {
                    "done" -> Actions.setDone(id, true)
                    "snooze" -> Actions.snooze(id, 10)
                }
            } finally {
                pending.finish()
            }
        }
    }
}

/** After a restart, set the alarms again. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        StickyApp.ready(context)
        Reminders.schedule(context)
        SyncWorker.periodic(context)
    }
}
