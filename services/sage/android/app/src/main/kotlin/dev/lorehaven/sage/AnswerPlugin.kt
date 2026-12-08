package dev.lorehaven.sage

import dev.quench.shell.*

import android.app.Activity
import android.content.Intent
import org.json.JSONObject

/** `answer.start` and `answer.stop`: the program says when a turn begins and ends, and this keeps the process for it. */
class AnswerPlugin(private val activity: Activity) : Plugin("answer") {
    override fun call(method: String, args: JSONObject, call: Call) {
        try {
            when (method) {
                "start" -> activity.startForegroundService(Intent(activity, AnswerService::class.java))
                "stop" -> activity.startService(Intent(activity, AnswerService::class.java).setAction(AnswerService.STOP))
                else -> return call.reject("unknown_method", "answer has no method `$method`")
            }
            call.resolve()
        } catch (e: Exception) {
            // Not allowed right now (the app is not in front): the answer then runs while the process lives.
            call.reject("not_allowed", e.message ?: "cannot start the service")
        }
    }
}
