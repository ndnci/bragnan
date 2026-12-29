package com.bragnan.glance

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle

/** Android asks why Bragnan reads health data: the app opens on its screen about privacy. Nothing is shown here. */
class WhyActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("bragnan://privacy")).setPackage(packageName))
    finish()
  }
}
