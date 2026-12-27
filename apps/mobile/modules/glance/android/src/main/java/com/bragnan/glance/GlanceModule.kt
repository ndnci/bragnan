package com.bragnan.glance

import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/** What the app gives its widgets (ADR-0220). */
class GlanceModule : Module() {
  private val context
    get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()

  override fun definition() = ModuleDefinition {
    Name("BragnanGlance")

    AsyncFunction("show") { look: String? ->
      Kept(context).keep(look)
      redraw(context)
    }

    Function("key") { Kept(context).key() }
  }
}
