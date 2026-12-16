package org.vertolis.agent

/** What an app spent on its images, as Android counts it from the start of the app. */
class DrawingTimes private constructor(
    val images: Int,
    private val late: Int,
    /** How many images took each time, in milliseconds. */
    private val counts: Map<Int, Int>,
) {

    /** Only what came after [earlier]. */
    fun since(earlier: DrawingTimes) = DrawingTimes(
        images - earlier.images,
        late - earlier.late,
        counts.mapValues { (time, count) -> count - (earlier.counts[time] ?: 0) },
    )

    override fun toString() =
        "$images images, $late late, time for one: ${SHARES.joinToString { "$it% under ${longest(it)} ms" }}"

    private fun longest(percent: Int): Int {
        var left = counts.values.sum() * percent / 100
        for ((time, count) in counts.toSortedMap()) {
            left -= count
            if (left <= 0 && count > 0) return time
        }
        return counts.filterValues { it > 0 }.keys.maxOrNull() ?: 0
    }

    companion object {
        private val SHARES = listOf(50, 90, 99)

        fun read(report: List<String>): DrawingTimes? {
            fun value(name: String) = report.firstOrNull { it.startsWith(name) }?.substringAfter(':')?.trim()
            val images = value("Total frames rendered")?.toIntOrNull() ?: return null
            return DrawingTimes(
                images,
                value("Janky frames")?.substringBefore(' ')?.toIntOrNull() ?: 0,
                value("HISTOGRAM").orEmpty().split(' ').mapNotNull { entry ->
                    val (time, count) = entry.split("ms=").takeIf { it.size == 2 } ?: return@mapNotNull null
                    time.toInt() to count.toInt()
                }.toMap(),
            )
        }
    }
}
