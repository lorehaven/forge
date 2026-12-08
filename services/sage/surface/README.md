# sage-surface
Sage on Android, drawn by the native renderer.

## What it is
The program the Android host starts (`quench android build-native` copies it into the app as `libquench_surface.so`): the screens of `sage-app` in their phone frame over `sage-host`, with no `WebView`. It reads touches and keys from stdin and writes frames to stdout.

## Use cases
- Build the app with `quench android build-native` and `quench build apk` (see the [Android page](../../../docs/services/sage/android.md)).

## Documentation
Full documentation: [services/sage](../../../docs/services/sage/index.md)
