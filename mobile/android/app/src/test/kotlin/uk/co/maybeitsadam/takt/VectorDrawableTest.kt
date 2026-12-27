package uk.co.maybeitsadam.takt

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A path Compose can't parse crashes the screen that draws it, and only there. */
class VectorDrawableTest {
    @Test
    fun everyVectorsPathHoldsOnlyPathCommands() {
        val drawables = File("src/main/res").walkTopDown()
            .filter { it.extension == "xml" && it.parentFile!!.name.startsWith("drawable") }.toList()
        assertTrue("no drawables found from ${File(".").absolutePath}", drawables.isNotEmpty())
        val pathData = Regex("pathData=\"([^\"]*)\"")
        val allowed = Regex("[MmLlHhVvCcSsQqTtAaZz0-9eE,.+\\-\\s]*")
        val bad = drawables.filter { file ->
            pathData.findAll(file.readText()).any { !allowed.matches(it.groupValues[1]) }
        }.map { it.name }
        assertEquals(emptyList<String>(), bad)
    }
}
