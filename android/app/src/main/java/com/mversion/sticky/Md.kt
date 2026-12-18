package com.mversion.sticky

/**
 * Formatting in notes: the same small Markdown as the Windows app (src/md.rs), read one line at
 * a time. Headings (# ), bullets (- ), numbers (1. ), checklists (- [ ] ), quotes (> ), a rule
 * (---), and in a line **bold**, *italic*, ~~struck~~, `code` and links. A picture sits on a
 * line of its own as ![picture](img:<name>). Positions are string indices (UTF-16), as in a
 * TextFieldValue.
 */
object Md {
    sealed class Kind {
        object Text : Kind()
        object Blank : Kind()
        data class Heading(val level: Int) : Kind()
        object Bullet : Kind()
        data class Number(val n: Int, val mark: Char) : Kind()
        data class Check(val done: Boolean) : Kind()
        object Quote : Kind()
        object Rule : Kind()
        data class Picture(val name: String) : Kind()
    }

    class Line(val kind: Kind, val indent: Int, val prefix: String, val body: String)

    fun line(s: String): Line {
        val t = s.trimStart(' ', '\t')
        val lead = s.length - t.length
        val indent = s.substring(0, lead).fold(0) { acc, c -> acc + (if (c == '\t') 2 else 1) } / 2
        fun mk(kind: Kind, n: Int) = Line(kind, indent, s.substring(0, lead + n), s.substring(lead + n))
        if (t.isBlank()) return mk(Kind.Blank, t.length)
        if (lead == 0) for ((h, level) in listOf("### " to 3, "## " to 2, "# " to 1)) if (t.startsWith(h)) return mk(Kind.Heading(level), h.length)
        picture(t.trimEnd())?.let { return mk(Kind.Picture(it), t.length) }
        if (t.trimEnd() in setOf("---", "***", "___")) return mk(Kind.Rule, t.length)
        for (b in listOf("- ", "* ", "+ ", "• ")) {
            if (!t.startsWith(b)) continue
            val r = t.substring(b.length)
            for ((c, d) in listOf("[ ] " to false, "[x] " to true, "[X] " to true)) if (r.startsWith(c)) return mk(Kind.Check(d), b.length + c.length)
            for ((c, d) in listOf("[ ]" to false, "[x]" to true, "[X]" to true)) if (r == c) return mk(Kind.Check(d), b.length + c.length)
            return mk(Kind.Bullet, b.length)
        }
        val digits = t.takeWhile { it in '0'..'9' }.length
        if (digits in 1..3) {
            for (m in listOf('.', ')')) {
                if (t.length > digits + 1 && t[digits] == m && t[digits + 1] == ' ') return mk(Kind.Number(t.substring(0, digits).toInt(), m), digits + 2)
            }
        }
        if (t.startsWith("> ")) return mk(Kind.Quote, 2)
        if (t == ">") return mk(Kind.Quote, 1)
        return mk(Kind.Text, 0)
    }

    fun picture(t: String): String? {
        if (!t.startsWith("![") || !t.endsWith(")")) return null
        val at = t.indexOf("](img:")
        if (at < 0) return null
        val name = t.substring(at + 6, t.length - 1)
        return if (nameOk(name)) name else null
    }

    fun nameOk(name: String): Boolean {
        val dot = name.indexOf('.')
        if (dot < 0) return false
        val stem = name.substring(0, dot)
        val ext = name.substring(dot + 1)
        return stem.length in 16..64 && stem.all { it in '0'..'9' || it in 'a'..'f' } && ext in setOf("png", "jpg", "gif", "webp")
    }

    /** Every picture the notes use. */
    fun pictures(text: String): List<String> {
        val out = mutableListOf<String>()
        var from = 0
        while (true) {
            val at = text.indexOf("](img:", from)
            if (at < 0) break
            val end = text.indexOf(')', at + 6).let { if (it < 0) text.length else it }
            val name = text.substring(at + 6, end)
            if (nameOk(name) && name !in out) out.add(name)
            from = end
        }
        return out
    }

    fun pictureLine(name: String) = "![picture](img:$name)"

    data class Fmt(val bold: Boolean = false, val italic: Boolean = false, val strike: Boolean = false, val code: Boolean = false, val marker: Boolean = false, val link: Boolean = false)
    class Span(val start: Int, var end: Int, val fmt: Fmt, val url: String?)

    /** The line's text in runs of one style, covering every character (marks included). */
    fun spans(s: String): List<Span> {
        val out = mutableListOf<Span>()
        fun push(a: Int, b: Int, f: Fmt, url: String? = null) {
            if (a >= b) return
            val l = out.lastOrNull()
            if (url == null && l != null && l.fmt == f && l.url == null && l.end == a) { l.end = b; return }
            out.add(Span(a, b, f, url))
        }
        fun opens(from: Int, m: String): Boolean {
            if (from >= s.length || s[from].isWhitespace()) return false
            val k = s.indexOf(m, from)
            return k > from && !s[k - 1].isWhitespace()
        }
        fun wordStart(i: Int) = i == 0 || s[i - 1].isWhitespace() || s[i - 1] in "([{\"'<"
        var bold = false
        var italic = false
        var strike = false
        var i = 0
        while (i < s.length) {
            val base = Fmt(bold, italic, strike)
            val mark = base.copy(marker = true)
            if ((s.startsWith("https://", i) || s.startsWith("http://", i)) && wordStart(i)) {
                var end = i
                while (end < s.length && !s[end].isWhitespace()) end++
                var ue = end
                while (ue > i && s[ue - 1] in ".,);:!?'\">") ue--
                push(i, ue, base.copy(link = true), s.substring(i, ue))
                i = ue
                continue
            }
            if (s[i] == '`') {
                val j = s.indexOf('`', i + 1)
                if (j > i + 1) {
                    push(i, i + 1, mark); push(i + 1, j, base.copy(code = true)); push(j, j + 1, mark)
                    i = j + 1
                    continue
                }
            }
            if (s.startsWith("**", i) && (bold || opens(i + 2, "**"))) { push(i, i + 2, mark); bold = !bold; i += 2; continue }
            if (s.startsWith("~~", i) && (strike || opens(i + 2, "~~"))) { push(i, i + 2, mark); strike = !strike; i += 2; continue }
            if (s[i] == '*' && !s.startsWith("**", i) && (italic || opens(i + 1, "*"))) { push(i, i + 1, mark); italic = !italic; i += 1; continue }
            if (s[i] == '[') {
                val close = s.indexOf("](", i)
                if (close > i + 1) {
                    val p = s.indexOf(')', close + 2)
                    if (p > 0) {
                        val url = s.substring(close + 2, p)
                        if ((url.startsWith("http://") || url.startsWith("https://")) && url.none { it.isWhitespace() }) {
                            push(i, i + 1, mark); push(i + 1, close, base.copy(link = true), url); push(close, p + 1, mark)
                            i = p + 1
                            continue
                        }
                    }
                }
            }
            push(i, i + 1, base)
            i++
        }
        return out
    }

    fun strip(s: String): String = spans(s).filter { !it.fmt.marker }.joinToString("") { s.substring(it.start, it.end) }

    /** Notes as plain text: marks gone, bullets as •, checklists as ☐ / ☑, pictures left out. */
    fun plain(text: String): String = text.lines().mapNotNull { l ->
        val p = line(l)
        val pad = "  ".repeat(p.indent)
        val body = strip(p.body)
        when (val k = p.kind) {
            is Kind.Picture, Kind.Rule -> null
            Kind.Blank -> ""
            Kind.Bullet -> "$pad• $body"
            is Kind.Number -> "$pad${k.n}${k.mark} $body"
            is Kind.Check -> "$pad${if (k.done) "☑" else "☐"} $body"
            else -> "$pad$body"
        }
    }.joinToString("\n").trim()

    // ------------------------------------------------------------ editing

    /** Bold (**), italic (*) or struck (~~) on or off for the selection; with none, the word at the cursor. */
    fun toggleWrap(text: String, a0: Int, b0: Int, m: String): Triple<String, Int, Int> {
        var a = minOf(a0, b0)
        var b = maxOf(a0, b0)
        val ml = m.length
        if (a == b) {
            fun word(c: Char) = c.isLetterOrDigit() || c == '\'' || c == '-'
            while (a > 0 && word(text[a - 1])) a--
            while (b < text.length && word(text[b])) b++
            if (a == b) return Triple(text.substring(0, a) + m + m + text.substring(a), a + ml, a + ml)
        }
        while (a < b && text[a].isWhitespace()) a++
        while (b > a && text[b - 1].isWhitespace()) b--
        if (a >= b) return Triple(text, a0, b0)
        val sel = text.substring(a, b)
        val solo = m != "*" || !text.substring(0, a).endsWith("**")
        if (a >= ml && text.substring(0, a).endsWith(m) && text.substring(b).startsWith(m) && solo) {
            return Triple(text.substring(0, a - ml) + sel + text.substring(b + ml), a - ml, b - ml)
        }
        if (sel.length > 2 * ml && sel.startsWith(m) && sel.endsWith(m) && (m != "*" || !sel.startsWith("**"))) {
            val inner = sel.substring(ml, sel.length - ml)
            return Triple(text.substring(0, a) + inner + text.substring(b), a, a + inner.length)
        }
        return Triple(text.substring(0, a) + m + sel + m + text.substring(b), a + ml, b + ml)
    }

    enum class LineStyle { Heading, Bullet, Number, Check, Quote }

    /** A line style on (or off, when the first line has it) for every line the selection touches. */
    fun toggleLines(text: String, a0: Int, b0: Int, style: LineStyle): Triple<String, Int, Int> {
        val a = minOf(a0, b0)
        val b = maxOf(a0, b0)
        val start = text.lastIndexOf('\n', a - 1).let { if (a == 0 || it < 0) 0 else it + 1 }
        val end = text.indexOf('\n', b).let { if (it < 0) text.length else it }
        val lines = text.substring(start, end).split('\n')
        val first = line(lines[0])
        val off = when (style) {
            LineStyle.Heading -> first.kind == Kind.Heading(3)
            LineStyle.Bullet -> first.kind == Kind.Bullet
            LineStyle.Number -> first.kind is Kind.Number
            LineStyle.Check -> first.kind is Kind.Check
            LineStyle.Quote -> first.kind == Kind.Quote
        }
        var n = 0
        var shift = 0
        val new = lines.mapIndexed { k, l ->
            val p = line(l)
            val pad = "  ".repeat(p.indent)
            if (p.kind is Kind.Picture || p.kind == Kind.Rule) return@mapIndexed l
            val body = if (p.kind == Kind.Blank) "" else p.body
            val prefix = if (off) {
                if (style == LineStyle.Heading) "" else pad
            } else when (style) {
                LineStyle.Heading -> when (first.kind) { Kind.Heading(1) -> "## "; Kind.Heading(2) -> "### "; else -> "# " }
                LineStyle.Bullet -> "$pad- "
                LineStyle.Number -> { n++; "$pad$n. " }
                LineStyle.Check -> "$pad- [ ] "
                LineStyle.Quote -> "> "
            }
            if (k == 0) shift = prefix.length - (if (p.kind == Kind.Blank) l.length else p.prefix.length)
            prefix + body
        }
        val joined = new.joinToString("\n")
        val t = text.substring(0, start) + joined + text.substring(end)
        if (lines.size == 1) {
            val old = first.prefix.length
            fun pos(c: Int) = maxOf(start, start + maxOf(c - start, old) + shift)
            return Triple(t, pos(a), pos(b))
        }
        return Triple(t, start, start + joined.length)
    }

    /** After Enter in a list: carry the list on, or end it when the item was left empty. */
    fun continueList(text: String, c: Int): Pair<String, Int>? {
        if (c == 0 || c > text.length || text[c - 1] != '\n') return null
        val prevStart = text.lastIndexOf('\n', c - 2).let { if (c < 2 || it < 0) 0 else it + 1 }
        val p = line(text.substring(prevStart, c - 1))
        val pad = "  ".repeat(p.indent)
        val next = when (val k = p.kind) {
            Kind.Bullet -> "$pad${p.prefix.trimStart().firstOrNull() ?: '-'} "
            is Kind.Check -> "$pad- [ ] "
            is Kind.Number -> "$pad${k.n + 1}${k.mark} "
            Kind.Quote -> "> "
            else -> return null
        }
        if (p.body.isBlank()) return text.substring(0, prevStart) + text.substring(c) to prevStart
        return text.substring(0, c) + next + text.substring(c) to c + next.length
    }

    fun insertPicture(text: String, c: Int, name: String): Pair<String, Int> {
        val before = text.substring(0, c)
        val after = text.substring(c)
        val ins = (if (before.isEmpty() || before.endsWith('\n')) "" else "\n") + pictureLine(name) + (if (after.startsWith('\n')) "" else "\n")
        return before + ins + after to c + ins.length
    }

    fun toggleCheck(text: String, n: Int): String = text.split('\n').mapIndexed { k, l ->
        val kind = line(l).kind
        if (k == n && kind is Kind.Check) {
            if (kind.done) l.replaceFirst(if (l.contains("[x]")) "[x]" else "[X]", "[ ]") else l.replaceFirst("[ ]", "[x]")
        } else l
    }.joinToString("\n")
}
