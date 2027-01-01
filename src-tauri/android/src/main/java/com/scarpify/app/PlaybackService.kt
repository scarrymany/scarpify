package com.scarpify.app

import android.app.*
import android.content.*
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.*
import android.util.Base64
import android.util.LruCache
import app.tauri.plugin.Channel
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

/** Foreground media service: keeps the native Rust player alive with the screen off.
 * It owns audio focus and the OS media session; audio itself remains in rodio/AAudio.
 *
 * The lock-screen card is drawn by Android from this session. Album art is a bitmap
 * (the system will not fetch the URL itself) plus the source URL when it is http(s).
 * Stock SystemUI paints the bitmap as the card background. HyperOS and MIUI replace
 * that template with their own card: a small cover thumb and a tinted background.
 * Public MediaSession APIs cannot force their full-bleed layout. On Xiaomi, Redmi and
 * POCO the notification is colorized with a color sampled from the cover, which those
 * skins use as the card tint. Other phones keep the previous uncolored MediaStyle so
 * the full-bleed cover stays. Like, repeat and shuffle are custom session actions. */
class PlaybackService: Service() {
    private lateinit var session: MediaSession
    private val noisy = object: BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) control("pause")
        }
    }

    override fun onCreate() {
        super.onCreate()
        instance = this
        val manager = getSystemService(NotificationManager::class.java)
        val channel = NotificationChannel(CHANNEL, "Music playback", NotificationManager.IMPORTANCE_LOW)
        channel.lockscreenVisibility = Notification.VISIBILITY_PUBLIC
        manager.createNotificationChannel(channel)
        session = MediaSession(this, "SCARPIFY")
        session.setCallback(object: MediaSession.Callback() {
            override fun onPlay() { try { resume(this@PlaybackService); control("resume") } catch (_: Exception) {} }
            override fun onPause() { control("pause") }
            override fun onStop() { control("stop"); stopSelf() }
            override fun onSkipToNext() { control("next") }
            override fun onSkipToPrevious() { control("previous") }
            override fun onSeekTo(pos: Long) {
                val clamped = if (duration > 0) pos.coerceIn(0, duration) else pos.coerceAtLeast(0)
                position = clamped
                control("seek:$clamped")
                refresh()
            }
            override fun onCustomAction(action: String, extras: Bundle?) {
                when (action) {
                    "like" -> liked = !liked
                    "repeat" -> repeatMode = when (repeatMode) {
                        "off" -> "all"
                        "all" -> "one"
                        else -> "off"
                    }
                    "shuffle" -> shuffle = !shuffle
                }
                control(action)
                refresh()
            }
        })
        session.isActive = true
        val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(noisy, filter, RECEIVER_NOT_EXPORTED)
        else @Suppress("DEPRECATION") registerReceiver(noisy, filter)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            "pause" -> control("pause")
            "resume" -> try { resume(this); control("resume") } catch (_: Exception) {}
            "next", "previous" -> control(intent.action!!)
            "like" -> { liked = !liked; control("like") }
            "repeat" -> {
                repeatMode = when (repeatMode) {
                    "off" -> "all"
                    "all" -> "one"
                    else -> "off"
                }
                control("repeat")
            }
            "shuffle" -> { shuffle = !shuffle; control("shuffle") }
            "stop" -> { control("stop"); stopSelf(); return START_NOT_STICKY }
        }
        refresh()
        // Never restart into phantom playback after the process was killed.
        return START_NOT_STICKY
    }

    private fun action(label: String, command: String, icon: Int): Notification.Action {
        val intent = Intent(this, PlaybackService::class.java).setAction(command)
        val pending = PendingIntent.getService(this, command.hashCode(), intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        return Notification.Action.Builder(icon, label, pending).build()
    }

    private fun playbackState(): PlaybackState {
        val playing = kind == "playing" || kind == "progress"
        val likeIcon = if (liked) R.drawable.ic_action_heart else R.drawable.ic_action_heart_outline
        val repeatIcon = if (repeatMode == "one") R.drawable.ic_action_repeat_one else R.drawable.ic_action_repeat
        val shuffleIcon = if (shuffle) R.drawable.ic_action_shuffle_on else R.drawable.ic_action_shuffle
        return PlaybackState.Builder()
            .setActions(
                PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                    PlaybackState.ACTION_STOP or PlaybackState.ACTION_SKIP_TO_NEXT or
                    PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO
            )
            .setState(
                if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                position,
                if (playing) 1f else 0f,
                SystemClock.elapsedRealtime(),
            )
            .addCustomAction(PlaybackState.CustomAction.Builder("like", if (liked) "Liked" else "Like", likeIcon).build())
            .addCustomAction(PlaybackState.CustomAction.Builder("repeat", "Repeat", repeatIcon).build())
            .addCustomAction(PlaybackState.CustomAction.Builder("shuffle", "Shuffle", shuffleIcon).build())
            .build()
    }

    fun pushState() {
        if (!this::session.isInitialized) return
        session.setPlaybackState(playbackState())
    }

    private fun refresh() {
        try {
            show(artBitmap)
        } catch (_: RuntimeException) {
            // A cover that is still too large for the notification binder must not kill playback.
            artBitmap = null
            show(null)
        }
    }

    private fun show(art: Bitmap?) {
        val open = packageManager.getLaunchIntentForPackage(packageName)
        val pending = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        session.setSessionActivity(pending)
        val playing = kind == "playing" || kind == "progress"
        val meta = MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST, artist)
            .putString(MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE, artist)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, duration)
        val httpArt = artHttp
        if (httpArt != null) {
            meta.putString(MediaMetadata.METADATA_KEY_ALBUM_ART_URI, httpArt)
            meta.putString(MediaMetadata.METADATA_KEY_ART_URI, httpArt)
            meta.putString(MediaMetadata.METADATA_KEY_DISPLAY_ICON_URI, httpArt)
        }
        if (art != null) {
            meta.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art)
            meta.putBitmap(MediaMetadata.METADATA_KEY_ART, art)
        }
        session.setMetadata(meta.build())
        session.setPlaybackState(playbackState())
        val likeIcon = if (liked) R.drawable.ic_action_heart else R.drawable.ic_action_heart_outline
        val repeatIcon = if (repeatMode == "one") R.drawable.ic_action_repeat_one else R.drawable.ic_action_repeat
        val xiaomi = xiaomiFamily()
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_scarpify)
            .setContentTitle(title)
            .setContentText(artist)
            .setContentIntent(pending)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setOnlyAlertOnce(true)
            .setOngoing(playing)
            .setColor(if (xiaomi && art != null) accent(art) else 0xFF151518.toInt())
            .setColorized(xiaomi && art != null)
            .addAction(action("Previous", "previous", android.R.drawable.ic_media_previous))
            .addAction(action(if (liked) "Liked" else "Like", "like", likeIcon))
            .addAction(if (playing) action("Pause", "pause", android.R.drawable.ic_media_pause) else action("Play", "resume", android.R.drawable.ic_media_play))
            .addAction(action("Next", "next", android.R.drawable.ic_media_next))
            .addAction(action("Repeat", "repeat", repeatIcon))
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 2, 3))
        if (art != null) notification.setLargeIcon(art)
        val built = notification.build()
        if (Build.VERSION.SDK_INT >= 29) startForeground(NOTIFICATION, built, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        else startForeground(NOTIFICATION, built)
    }

    override fun onBind(intent: Intent?) = null
    override fun onTaskRemoved(rootIntent: Intent?) { control("stop"); stopSelf() }
    override fun onDestroy() {
        instance = null
        if (wakeLock?.isHeld == true) wakeLock?.release()
        main.removeCallbacks(expirePause)
        control("stop")
        unregisterReceiver(noisy)
        session.release()
        focus?.let { audioManager?.abandonAudioFocusRequest(it) }
        focus = null
        instance = null
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "scarpify-playback-art"
        private const val NOTIFICATION = 41
        private const val ART_EDGE = 320
        private const val ART_BYTES = 2_000_000
        var channel: Channel? = null
        private var instance: PlaybackService? = null
        private var audioManager: AudioManager? = null
        private var focus: AudioFocusRequest? = null
        private var title = "SCARPIFY"
        private var artist = ""
        private var duration = 0L
        private var position = 0L
        private var kind = "paused"
        private var liked = false
        private var repeatMode = "off"
        private var shuffle = false
        private var artUrl = ""
        private var artHttp: String? = null
        private var artBitmap: Bitmap? = null
        private var artGeneration = 0
        private var lastWakeRefresh = 0L
        private var lastStatePush = 0L
        private var resumeAfterFocus = false
        private val main = Handler(Looper.getMainLooper())
        private val loader = Executors.newSingleThreadExecutor()
        private val cache = LruCache<String, Bitmap>(4)
        private var wakeLock: PowerManager.WakeLock? = null
        private val expirePause = Runnable { if (kind == "paused") instance?.stopSelf() }

        fun control(action: String) {
            if (action == "pause" || action == "stop") resumeAfterFocus = false
            channel?.sendObject(action)
        }

        fun prepare(context: Context, trackTitle: String, trackArtist: String, durationMs: Long, artwork: String) {
            title = trackTitle; artist = trackArtist; duration = durationMs; position = 0
            setArtwork(artwork)
            resume(context)
        }

        fun syncSession(isLiked: Boolean, repeat: String, isShuffle: Boolean, artwork: String) {
            liked = isLiked
            repeatMode = if (repeat == "all" || repeat == "one") repeat else "off"
            shuffle = isShuffle
            if (artwork.isNotEmpty() || artUrl.isNotEmpty()) setArtwork(artwork)
            main.post { instance?.refresh() }
        }

        private fun xiaomiFamily(): Boolean {
            val brand = Build.BRAND
            val manufacturer = Build.MANUFACTURER
            return listOf(brand, manufacturer).any {
                it.equals("Xiaomi", true) || it.equals("Redmi", true) || it.equals("POCO", true)
            }
        }

        private fun accent(bitmap: Bitmap): Int {
            val tiny = Bitmap.createScaledBitmap(bitmap, 8, 8, true)
            var red = 0L
            var green = 0L
            var blue = 0L
            var count = 0
            for (y in 0 until tiny.height) {
                for (x in 0 until tiny.width) {
                    val pixel = tiny.getPixel(x, y)
                    if (Color.alpha(pixel) < 128) continue
                    red += Color.red(pixel)
                    green += Color.green(pixel)
                    blue += Color.blue(pixel)
                    count++
                }
            }
            if (tiny !== bitmap) tiny.recycle()
            if (count == 0) return 0xFF151518.toInt()
            return Color.rgb((red / count).toInt(), (green / count).toInt(), (blue / count).toInt())
        }

        private fun setArtwork(url: String) {
            if (url == artUrl && (artBitmap != null || url.isEmpty())) return
            artUrl = url
            artHttp = if (url.startsWith("http://") || url.startsWith("https://")) url else null
            val cached = if (url.isEmpty()) null else cache.get(url)
            artBitmap = cached
            if (url.isEmpty() || cached != null) {
                main.post { instance?.refresh() }
                return
            }
            val generation = ++artGeneration
            loader.execute {
                val bitmap = decodeArt(url) ?: return@execute
                main.post {
                    if (generation != artGeneration) return@post
                    cache.put(url, bitmap)
                    artBitmap = bitmap
                    instance?.refresh()
                }
            }
        }

        private fun decodeArt(url: String): Bitmap? = try {
            val bytes = if (url.startsWith("data:")) decodeDataUrl(url) else download(url)
            bytes?.let { scale(it) }
        } catch (_: Exception) {
            null
        }

        private fun decodeDataUrl(url: String): ByteArray? {
            val comma = url.indexOf(',')
            if (comma < 0) return null
            val meta = url.substring(0, comma)
            val payload = url.substring(comma + 1)
            return if (meta.contains(";base64")) Base64.decode(payload, Base64.DEFAULT)
            else java.net.URLDecoder.decode(payload, "UTF-8").toByteArray()
        }

        private fun download(url: String): ByteArray? {
            val connection = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = 8_000
                readTimeout = 8_000
                instanceFollowRedirects = true
                setRequestProperty("User-Agent", "SCARPIFY")
            }
            try {
                if (connection.responseCode !in 200..299) return null
                return connection.inputStream.use { input ->
                    val buffer = ByteArrayOutputStream()
                    val chunk = ByteArray(16 * 1024)
                    var total = 0
                    while (true) {
                        val read = input.read(chunk)
                        if (read < 0) break
                        total += read
                        if (total > ART_BYTES) return null
                        buffer.write(chunk, 0, read)
                    }
                    buffer.toByteArray()
                }
            } finally {
                connection.disconnect()
            }
        }

        private fun scale(bytes: ByteArray): Bitmap? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            var sample = 1
            while (bounds.outWidth / sample > ART_EDGE * 2 || bounds.outHeight / sample > ART_EDGE * 2) sample *= 2
            val opts = BitmapFactory.Options().apply { inSampleSize = sample }
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
        }

        fun resume(context: Context) {
            audioManager = context.applicationContext.getSystemService(AudioManager::class.java)
            if (focus == null) focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                .setOnAudioFocusChangeListener({ change ->
                    when (change) {
                        AudioManager.AUDIOFOCUS_LOSS -> control("pause")
                        AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                            val wasPlaying = kind == "playing" || kind == "progress"
                            control("pause"); resumeAfterFocus = wasPlaying
                        }
                        AudioManager.AUDIOFOCUS_GAIN -> if (resumeAfterFocus) { resumeAfterFocus = false; control("resume") }
                    }
                }, main).build()
            if (audioManager!!.requestAudioFocus(focus!!) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
                throw IllegalStateException("Another application owns audio focus")
            main.removeCallbacks(expirePause)
            try {
                context.startForegroundService(Intent(context, PlaybackService::class.java))
            } catch (error: RuntimeException) {
                audioManager?.abandonAudioFocusRequest(focus!!)
                resumeAfterFocus = false
                if (wakeLock?.isHeld == true) wakeLock?.release()
                throw error
            }
            if (wakeLock == null) wakeLock = context.applicationContext.getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "scarpify:playback").apply { setReferenceCounted(false) }
            wakeLock?.acquire(10 * 60 * 1000L)
        }

        fun update(state: String, positionMs: Long) {
            main.post {
                if (state == "progress") {
                    position = positionMs
                    val now = SystemClock.elapsedRealtime()
                    if (now - lastStatePush > 1_000) {
                        lastStatePush = now
                        wakeLock?.acquire(10 * 60 * 1000L)
                        lastWakeRefresh = now
                        instance?.pushState()
                    }
                    return@post
                }
                if (state == "stopped") { instance?.stopSelf(); return@post }
                kind = state; position = positionMs
                if (state == "playing") {
                    main.removeCallbacks(expirePause)
                    wakeLock?.acquire(10 * 60 * 1000L)
                } else if (state == "paused" || state == "ended" || state == "error") {
                    if (wakeLock?.isHeld == true) wakeLock?.release()
                    if (state != "paused") kind = "paused"
                    main.removeCallbacks(expirePause)
                    main.postDelayed(expirePause, 10 * 60 * 1000L)
                }
                lastStatePush = SystemClock.elapsedRealtime()
                instance?.refresh()
            }
        }
    }
}
