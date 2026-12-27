package com.bragnan.glance

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.text.format.DateUtils
import android.view.View
import android.widget.RemoteViews
import java.text.DateFormat
import java.text.NumberFormat

/** Opens a screen of the app, and nothing else of the phone. */
private fun opens(context: Context, path: String): PendingIntent {
  val intent = Intent(Intent.ACTION_VIEW, Uri.parse("bragnan://$path"))
    .setPackage(context.packageName)
    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
  val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
  return PendingIntent.getActivity(context, path.substringBefore("&").hashCode(), intent, flags)
}

/** Ask something: by writing, with a picture, or by talking. */
class AskWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    val key = Kept(context).key()
    val views = RemoteViews(context.packageName, R.layout.glance_ask)
    // Said again: the language of the phone may have changed.
    views.setTextViewText(R.id.glance_write, context.getString(R.string.glance_ask))
    views.setOnClickPendingIntent(R.id.glance_write, opens(context, "chat?start=write&key=$key"))
    views.setOnClickPendingIntent(R.id.glance_picture, opens(context, "chat?start=picture&key=$key"))
    views.setOnClickPendingIntent(R.id.glance_talk, opens(context, "chat?start=talk&key=$key"))
    manager.updateAppWidget(ids, views)
  }
}

/** What waits for the person, and the tasks of the day, as the app last saw them. */
class TodayWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    manager.updateAppWidget(ids, draw(context, Kept(context).look()))
  }

  private fun draw(context: Context, look: Look?): RemoteViews {
    val views = RemoteViews(context.packageName, R.layout.glance_today)
    val there = if (look == null) View.GONE else View.VISIBLE
    views.setViewVisibility(R.id.glance_empty, if (look == null) View.VISIBLE else View.GONE)
    views.setViewVisibility(R.id.glance_numbers, there)
    views.setViewVisibility(R.id.glance_titles, there)
    views.setViewVisibility(R.id.glance_seen, there)
    views.setOnClickPendingIntent(android.R.id.background, opens(context, "chat"))
    if (look == null) return views

    val number = NumberFormat.getIntegerInstance()
    val today = look.today()
    views.setTextViewText(R.id.glance_waiting_count, number.format(look.waiting))
    views.setTextViewText(R.id.glance_tasks_count, number.format(today.size))
    views.setTextViewText(R.id.glance_titles, today.mapNotNull { it.title }.take(TITLES).joinToString("\n"))
    // The hour, or the day when it is not this one.
    val at = DateUtils.formatSameDayTime(
      look.at * 1000, System.currentTimeMillis(), DateFormat.MEDIUM, DateFormat.SHORT,
    )
    views.setTextViewText(R.id.glance_seen, context.getString(R.string.glance_seen, at))
    views.setOnClickPendingIntent(R.id.glance_waiting, opens(context, "inbox"))
    views.setOnClickPendingIntent(R.id.glance_tasks, opens(context, "tasks"))
    views.setOnClickPendingIntent(R.id.glance_titles, opens(context, "tasks"))
    return views
  }

  private companion object {
    /** As many as the widget has room for once it is made taller; what does not fit is cut. */
    const val TITLES = 8
  }
}

/** Draws those that are on the home screen again. */
internal fun redraw(context: Context) {
  val manager = AppWidgetManager.getInstance(context) ?: return
  for (widget in listOf(AskWidget(), TodayWidget())) {
    val ids = manager.getAppWidgetIds(ComponentName(context, widget.javaClass))
    if (ids.isNotEmpty()) widget.onUpdate(context, manager, ids)
  }
}
