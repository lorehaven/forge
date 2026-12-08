package dev.lorehaven.sage

import dev.quench.shell.*

import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import org.json.JSONObject

/**
 * `camera.capture`: the system's camera app takes one photo and the answer is `{uri}`, a content URI the `files` plugin can
 * `stat` and `read`. The photo is made in the person's pictures, as any camera does; no camera permission is needed because
 * the app does not open the camera itself.
 */
class CameraPlugin(private val activity: Activity) : Plugin("camera") {
    private var pending: Call? = null
    private var target: Uri? = null

    override fun call(method: String, args: JSONObject, call: Call) {
        if (method != "capture") return call.reject("unknown_method", "camera has no method `$method`")
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, "sage-" + System.currentTimeMillis() + ".jpg")
            put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
        }
        val uri = activity.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
            ?: return call.reject("not_allowed", "no place for the photo")
        pending = call
        target = uri
        try {
            val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
                .putExtra(MediaStore.EXTRA_OUTPUT, uri)
                .addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
            activity.startActivityForResult(intent, CAPTURE)
        } catch (e: Exception) {
            activity.contentResolver.delete(uri, null, null)
            pending = null
            call.reject("no_camera", e.message ?: "there is no camera app")
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != CAPTURE) return
        val call = pending ?: return
        val uri = target
        pending = null
        target = null
        if (resultCode != Activity.RESULT_OK || uri == null) {
            // No photo was taken: do not leave an empty entry behind.
            if (uri != null) activity.contentResolver.delete(uri, null, null)
            return call.reject("cancelled", "no photo was taken")
        }
        call.resolve(JSONObject().put("uri", uri.toString()))
    }

    companion object {
        const val CAPTURE = 0x5103
    }
}
