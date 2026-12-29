package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertTrue
import org.junit.Test

class FreshReaderTest {
    @Test
    fun freshReaderSystemUsesEnglishForEnglishLocaleAndPortugueseByDefault() {
        val pt = freshReaderSystem()
        val en = freshReaderSystem("en-US")

        assertTrue(pt.contains("leitor novo"))
        assertTrue(en.contains("fresh reader"))
    }
}
