package io.github.playertwo1.promptlens

import android.app.Application

class PromptLensApp : Application() {
    val graph: AppGraph by lazy { AppGraph(this) }
}
