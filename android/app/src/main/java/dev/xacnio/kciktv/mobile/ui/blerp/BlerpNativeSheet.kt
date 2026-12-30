package dev.xacnio.kciktv.mobile.ui.blerp

import android.animation.ObjectAnimator
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.SpannableString
import android.text.Spanned
import android.text.TextWatcher
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import androidx.core.content.edit
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.resource.bitmap.CircleCrop
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.api.RustCore
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.max
import kotlin.math.min

internal class BlerpNativeSheet(private val activity: MobilePlayerActivity) : BlerpBoardHost {

    private enum class Screen { HOME, LIBRARY, WALLET, SOUND }
    private enum class ToastKind { SUCCESS, ERROR, INFO }

    private sealed class Sounds {
        object Idle : Sounds()
        object Loading : Sounds()
        object Failed : Sounds()
        class Ready(var page: Int, var more: Boolean) : Sounds() {
            var loadingMore = false
            var moreFailed = false
        }
    }

    /** A curated section under the grid ("All Sounds", "All TTS", "All Video"). */
    private class Section(val kind: String, var next: Int?, val seed: Int) {
        val list = mutableListOf<BlerpItem>()
        var loading = false
        var failed = false
        var open = true
    }

    private val ctx: Context get() = activity
    private val main = Handler(Looper.getMainLooper())
    private val prefs by lazy { activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE) }

    private var slug: String? = null
    override var board: BlerpBoard? = null
        private set
    private var boardLoading = false
    private var boardFailed = false
    private var screen = Screen.HOME
    private var back = Screen.HOME
    private var current: BlerpItem? = null
    private var query = ""
    private var tab = ""
    private val seen = mutableSetOf<String>()
    private var sounds: Sounds = Sounds.Idle
    private val list = mutableListOf<BlerpItem>()
    private var generation = 0
    private var libraryFilter = "all"
    private val collections = mutableListOf<BlerpCollection>()
    private val sections = mutableListOf<Section>()
    private var previewId: String? = null
    private var previewLoading = false
    private var previewFailed: String? = null
    private var previewPlayer: MediaPlayer? = null
    private var sending: String? = null
    private var saving: String? = null
    private var payOpen = false
    private var claiming = false
    private var claimed: Pair<Long, Long>? = null
    private var claimFailedAt = 0L
    private var loginAsked = false
    private var whatOpen = false
    private var chipsHidden = false
    override var beetsChosen = true
        private set
    private var loadJob: Job? = null
    private var searchJob: Job? = null

    private var dialog: BottomSheetDialog? = null
    private lateinit var headerBox: FrameLayout
    private lateinit var bodyBox: FrameLayout
    private lateinit var footBox: FrameLayout
    private lateinit var overlayBox: FrameLayout
    private lateinit var grid: RecyclerView
    private lateinit var layout: GridLayoutManager
    private lateinit var screenBox: FrameLayout
    private lateinit var homeHeader: LinearLayout
    private lateinit var leadSlot: FrameLayout
    private lateinit var searchIcon: ImageView
    private lateinit var searchPill: LinearLayout
    private lateinit var searchField: EditText
    private lateinit var searchClear: ImageView
    private lateinit var chipsScroll: HorizontalScrollView
    private lateinit var chipsRow: LinearLayout
    private var confetti: ImageView? = null
    private var toastView: View? = null
    private var menuView: View? = null
    private var playButton: View? = null
    private val adapter = BlerpBoardAdapter(this)

    private val cookies: String? get() = activity.prefs.savedBlerpCookies?.takeIf { it.isNotBlank() }
    private val signedIn: Boolean get() = board?.signedIn ?: (cookies != null)
    private val gridView: Boolean get() = prefs.getBoolean(PREF_GRID, true)
    private val previewVolume: Float get() = prefs.getFloat(PREF_VOLUME, 1f).coerceIn(0f, 1f)

    private fun pointsLabel(): String =
        board?.pointsName?.takeIf { it.isNotBlank() } ?: ctx.getString(R.string.blerp_points_default)

    override fun streamerName(): String = board?.streamerName?.takeIf { it.isNotBlank() } ?: slug.orEmpty()

    fun show(channelSlug: String) {
        if (slug != channelSlug) reset(channelSlug)
        dialog?.dismiss()
        val dialog = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity, R.style.Theme_KcikTV_Dialog)
        this.dialog = dialog
        val root = buildRoot()
        dialog.setContentView(root)
        activity.activeBottomSheets.add(dialog)

        dialog.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet)?.let { bs ->
            bs.setBackgroundColor(Color.TRANSPARENT)
            val behavior = BottomSheetBehavior.from(bs)
            val height = (activity.resources.displayMetrics.heightPixels * 0.88).toInt()
            bs.layoutParams.height = height
            behavior.peekHeight = height
            behavior.skipCollapsed = true
            behavior.isDraggable = false
            behavior.state = BottomSheetBehavior.STATE_EXPANDED
            dragHandle?.setOnTouchListener { _, event ->
                when (event.action) {
                    MotionEvent.ACTION_DOWN -> behavior.isDraggable = true
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> main.post { behavior.isDraggable = false }
                }
                false
            }
        }
        dialog.setOnKeyListener { _, keyCode, event ->
            if (keyCode == KeyEvent.KEYCODE_BACK && event.action == KeyEvent.ACTION_UP) goBack() else keyCode == KeyEvent.KEYCODE_BACK
        }
        dialog.setOnDismissListener {
            activity.activeBottomSheets.remove(dialog)
            stopPreview()
            if (this.dialog === dialog) this.dialog = null
        }
        dialog.show()
        go(screen, keepBack = true)
        if (board == null && !boardLoading) loadBoard() else if (sounds is Sounds.Idle) loadSounds(1)
        startTicker()
    }

    /** Blerp's own page closed: back from signing in there, the channel is asked again. */
    fun onWebClosed() {
        if (dialog?.isShowing == true && (loginAsked || !signedIn)) refreshLookup()
    }

    private fun reset(channelSlug: String) {
        slug = channelSlug
        board = null
        boardLoading = false
        boardFailed = false
        screen = Screen.HOME
        back = Screen.HOME
        current = null
        query = ""
        tab = ""
        seen.clear()
        sounds = Sounds.Idle
        list.clear()
        collections.clear()
        sections.clear()
        claimed = null
        loginAsked = false
        generation++
    }

    private var dragHandle: View? = null

    private fun buildRoot(): View {
        val root = FrameLayout(ctx).apply {
            background = GradientDrawable().apply {
                setColor(BlerpLook.C8)
                val r = ctx.dp(14f).toFloat()
                cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
            }
            clipToOutline = true
        }
        val column = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        val handle = FrameLayout(ctx).apply {
            setBackgroundColor(BlerpLook.C9)
            addView(View(ctx).apply { background = rounded(ctx, BlerpLook.white(0.25f), 2f) },
                flp(ctx.dp(36f), ctx.dp(4f), Gravity.CENTER))
        }
        dragHandle = handle
        column.addView(handle, lp(MATCH, ctx.dp(16f)))
        headerBox = FrameLayout(ctx)
        column.addView(headerBox, lp(MATCH, WRAP))
        bodyBox = FrameLayout(ctx)
        column.addView(bodyBox, lp(MATCH, 0, 1f))
        footBox = FrameLayout(ctx)
        column.addView(footBox, lp(MATCH, WRAP))
        root.addView(column, flp(MATCH, MATCH))
        overlayBox = FrameLayout(ctx)
        root.addView(overlayBox, flp(MATCH, MATCH))

        buildHomeHeader()
        buildGrid()
        screenBox = FrameLayout(ctx).apply { setBackgroundColor(BlerpLook.C8) }
        bodyBox.addView(grid, flp(MATCH, MATCH))
        bodyBox.addView(screenBox, flp(MATCH, MATCH))
        confetti = null
        toastView = null
        menuView = null
        return root
    }

    private fun buildGrid() {
        grid = RecyclerView(ctx).apply {
            clipToPadding = false
            setPadding(dp(7f), dp(2f), dp(7f), dp(8f))
            itemAnimator = null
            overScrollMode = View.OVER_SCROLL_NEVER
        }
        layout = GridLayoutManager(ctx, 4)
        layout.spanSizeLookup = object : GridLayoutManager.SpanSizeLookup() {
            override fun getSpanSize(position: Int) =
                if (adapter.items.getOrNull(position)?.fullWidth != false) layout.spanCount else 1
        }
        grid.layoutManager = layout
        grid.adapter = adapter
        grid.addOnLayoutChangeListener { v, _, _, _, _, _, _, _, _ ->
            val widthDp = (v.width - v.paddingLeft - v.paddingRight) / ctx.resources.displayMetrics.density
            val columns = max(3, (widthDp / 100f).toInt())
            if (v.width > 0 && columns != layout.spanCount) v.post { layout.spanCount = columns }
        }
        grid.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
                // Scrolling down past 50 dp hides the tab row; up brings it back.
                val offset = recyclerView.computeVerticalScrollOffset()
                val hide = if (dy > 0) offset > ctx.dp(50f) else if (dy < 0) false else chipsHidden
                if (hide != chipsHidden) {
                    chipsHidden = hide
                    renderChips()
                }
                if (dy <= 0) return
                // Near the bottom: the next page (the extension's infinite scroll), then the sections'.
                if (layout.findLastVisibleItemPosition() < adapter.itemCount - layout.spanCount * 2) return
                val s = sounds
                if (s is Sounds.Ready && s.more && !s.loadingMore && !s.moreFailed) {
                    loadSounds(s.page + 1)
                } else if (sections.isNotEmpty()) {
                    moreSections()
                }
            }
        })
    }

    private fun go(to: Screen, keepBack: Boolean = false) {
        val from = screen
        val reload = (from != Screen.LIBRARY && to == Screen.LIBRARY) || (from == Screen.LIBRARY && to == Screen.HOME)
        if (!keepBack && to == Screen.SOUND && from != Screen.SOUND) back = from
        screen = to
        payOpen = false
        closeMenu()
        hideKeyboard()
        renderHeader()
        if (reload) {
            collections.clear()
            grid.scrollToPosition(0)
            chipsHidden = false
            loadSounds(1)
        }
        render()
    }

    /** Back: the menu, a screen, then the sheet. */
    private fun goBack(): Boolean {
        when {
            menuView != null -> closeMenu()
            screen == Screen.SOUND -> {
                stopPreview()
                go(back)
            }
            screen != Screen.HOME -> go(Screen.HOME)
            else -> dialog?.dismiss()
        }
        return true
    }

    private fun openSoundScreen(item: BlerpItem) {
        stopPreview()
        current = item
        go(Screen.SOUND)
    }

    override fun openSound(item: BlerpItem) = openSoundScreen(item)

    private fun render() {
        if (dialog == null) return
        when (screen) {
            Screen.HOME, Screen.LIBRARY -> {
                grid.visibility = View.VISIBLE
                screenBox.visibility = View.GONE
                screenBox.removeAllViews()
                renderChips()
                adapter.submit(boardItems())
            }
            Screen.WALLET -> {
                grid.visibility = View.GONE
                screenBox.visibility = View.VISIBLE
                screenBox.removeAllViews()
                screenBox.addView(walletScreen(), flp(MATCH, MATCH))
            }
            Screen.SOUND -> {
                grid.visibility = View.GONE
                screenBox.visibility = View.VISIBLE
                screenBox.removeAllViews()
                current?.let { screenBox.addView(soundScreen(it), flp(MATCH, MATCH)) }
            }
        }
        renderFoot()
    }

    private fun renderHeader() {
        headerBox.removeAllViews()
        when (screen) {
            Screen.HOME, Screen.LIBRARY -> {
                val library = screen == Screen.LIBRARY
                leadSlot.removeAllViews()
                leadSlot.addView(
                    if (library) iconButton(ctx, R.drawable.ic_arrow_back, 22f, ctx.getString(R.string.blerp_home)) { go(Screen.HOME) }
                    else iconButton(ctx, R.drawable.ic_menu, 24f, ctx.getString(R.string.blerp_menu)) { openMenu() }
                )
                searchIcon.setImageResource(if (library) R.drawable.ic_heart_outline else R.drawable.ic_search)
                searchField.hint = ctx.getString(if (library) R.string.blerp_search_library else R.string.blerp_search_placeholder)
                headerBox.addView(homeHeader, flp(MATCH, WRAP))
            }
            Screen.WALLET -> headerBox.addView(walletHeader(), flp(MATCH, WRAP))
            Screen.SOUND -> current?.let { headerBox.addView(soundHeader(it), flp(MATCH, WRAP)) }
        }
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun buildHomeHeader() {
        homeHeader = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BlerpLook.C9)
            setPadding(0, 0, 0, ctx.dp(2f))
        }
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(4f), ctx.dp(2f), ctx.dp(4f), ctx.dp(4f))
        }
        leadSlot = FrameLayout(ctx)
        row.addView(leadSlot, lp(WRAP, WRAP))
        searchIcon = icon(ctx, R.drawable.ic_search, 18f, BlerpLook.white(0.7f))
        searchField = EditText(ctx).apply {
            background = null
            setPadding(ctx.dp(6f), 0, ctx.dp(4f), 0)
            setTextColor(BlerpLook.NOT_BLACK)
            setHintTextColor(BlerpLook.white(0.45f))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            isSingleLine = true
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            layoutParams = lp(0, MATCH, 1f)
        }
        searchClear = icon(ctx, R.drawable.ic_close, 18f, BlerpLook.white(0.7f)).apply {
            val pad = ctx.dp(6f)
            setPadding(pad, pad, pad, pad)
            layoutParams = lp(ctx.dp(30f), ctx.dp(30f))
            visibility = View.GONE
            setOnClickListener { searchField.setText("") }
        }
        searchPill = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(10f), 0, ctx.dp(4f), 0)
            background = rounded(ctx, BlerpLook.C8, 24f, Color.TRANSPARENT)
            addView(searchIcon)
            addView(searchField)
            addView(searchClear)
        }
        row.addView(searchPill, lp(0, ctx.dp(38f), 1f))
        row.addView(iconButton(ctx, R.drawable.ic_close, 22f, ctx.getString(R.string.close)) { dialog?.dismiss() })
        homeHeader.addView(row)

        chipsRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(ctx.dp(8f), ctx.dp(2f), ctx.dp(8f), ctx.dp(8f))
        }
        chipsScroll = HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            addView(chipsRow)
        }
        homeHeader.addView(chipsScroll, lp(MATCH, WRAP))

        searchField.setText(query)
        searchField.setOnFocusChangeListener { _, focused ->
            searchPill.background = rounded(ctx, BlerpLook.C8, 24f, if (focused) BlerpLook.NOT_BLACK else Color.TRANSPARENT)
            searchIcon.imageTintList = android.content.res.ColorStateList.valueOf(if (focused) Color.WHITE else BlerpLook.white(0.7f))
        }
        searchField.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                val text = s?.toString().orEmpty()
                searchClear.visibility = if (text.isEmpty()) View.GONE else View.VISIBLE
                if (text.trim() == query.trim()) return
                query = text
                searchJob?.cancel()
                searchJob = activity.lifecycleScope.launch {
                    delay(SEARCH_DELAY_MS)
                    loadSounds(1)
                }
            }
        })
        searchField.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_SEARCH) {
                searchJob?.cancel()
                query = searchField.text.toString()
                loadSounds(1)
                hideKeyboard()
                true
            } else false
        }
    }

    /** The tab row: the streamer's tabs, their own chips before "Other". */
    private fun tabs(): List<Pair<String, String>> {
        val b = board ?: return emptyList()
        val out = b.tabs.orEmpty().map { key ->
            key to when (key) {
                BlerpBoard.TAB_ALL -> ctx.getString(R.string.blerp_tab_all)
                BlerpBoard.TAB_SOUND -> ctx.getString(R.string.blerp_tab_sound)
                BlerpBoard.TAB_TTS -> "TTS"
                BlerpBoard.TAB_VIDEO -> ctx.getString(R.string.blerp_tab_video)
                else -> ctx.getString(R.string.blerp_tab_other)
            }
        }.toMutableList()
        val chips = visibleChips().map { it.key.orEmpty() to it.label.orEmpty() }
        val at = out.indexOfFirst { it.first == BlerpBoard.TAB_OTHER }.let { if (it < 0) out.size else it }
        out.addAll(at, chips)
        return out
    }

    private fun visibleChips(): List<BlerpChip> = board?.chips.orEmpty().filter { it.key != null && it.visible(seen) }

    private fun renderChips() {
        if (!::chipsRow.isInitialized) return
        chipsRow.removeAllViews()
        if (screen == Screen.LIBRARY) {
            LIBRARY_FILTERS.forEach { (key, label) ->
                chipsRow.addView(chip(ctx.getString(label), key == libraryFilter) { pickFilter(key) })
            }
            chipsScroll.visibility = View.VISIBLE
            return
        }
        val tabs = tabs()
        chipsScroll.visibility = if (tabs.size > 1 && !chipsHidden) View.VISIBLE else View.GONE
        val shown = tab.ifEmpty { BlerpBoard.TAB_ALL }
        tabs.forEach { (key, label) -> chipsRow.addView(chip(label, key == shown) { selectTab(key) }) }
    }

    private fun chip(label: String, on: Boolean, onClick: () -> Unit): TextView =
        text(ctx, label, 13f, if (on) Color.BLACK else Color.WHITE, semibold = on).apply {
            gravity = Gravity.CENTER
            minHeight = ctx.dp(28f)
            setPadding(ctx.dp(12f), 0, ctx.dp(12f), 0)
            background = pressable(ctx, rounded(ctx, if (on) Color.WHITE else BlerpLook.C8, 8f), 8f, light = !on)
            layoutParams = lp(WRAP, ctx.dp(28f)).apply { marginEnd = ctx.dp(6f) }
            setOnClickListener { onClick() }
        }

    /** A tab picked: the shown one again goes back to All (as the extension's chips). */
    private fun selectTab(key: String) {
        val picked = if (key == BlerpBoard.TAB_ALL || key == tab) "" else key
        grid.scrollToPosition(0)
        if (picked != tab) {
            tab = picked
            loadSounds(1)
        } else render()
    }

    private fun pickFilter(key: String) {
        if (key == libraryFilter) return
        libraryFilter = key
        collections.clear()
        grid.scrollToPosition(0)
        loadSounds(1)
    }

    private fun boardItems(): List<BoardItem> {
        val library = screen == Screen.LIBRARY
        val out = mutableListOf<BoardItem>()
        if (library && collections.isNotEmpty()) out += BoardItem.Collections(collections.toList())
        if (!library && board?.gifting == true) out += BoardItem.WalletCard
        if (board == null && boardFailed) {
            out += BoardItem.Retry(false, -1)
            return out
        }
        val grid = gridView
        when (val s = sounds) {
            Sounds.Idle, Sounds.Loading -> repeat(if (grid) 12 else 6) { out += BoardItem.Skeleton(it, !grid) }
            Sounds.Failed -> out += BoardItem.Retry(false, -1)
            is Sounds.Ready -> {
                if (list.isEmpty() && !(library && collections.isNotEmpty())) {
                    out += if (library) BoardItem.LibraryEmpty(query.isNotBlank()) else BoardItem.EmptyCard
                } else {
                    // One or two sounds and nothing more: wide cards (the extension's).
                    val wide = grid && !library && !s.more && tab.isEmpty() && query.isBlank() && list.size <= 2
                    list.forEach { out += if (grid && !wide) BoardItem.Tile(it, 0) else BoardItem.Row(it, 0) }
                    if (s.loadingMore) out += BoardItem.LoadingMore(-1)
                    if (s.moreFailed) out += BoardItem.Retry(true, -1)
                }
            }
        }
        if (!library) {
            val searching = query.isNotBlank()
            sections.forEachIndexed { i, section ->
                val title = ctx.getString(
                    when (section.kind) {
                        "tts" -> R.string.blerp_all_tts
                        "video" -> R.string.blerp_all_video
                        else -> R.string.blerp_all_sounds
                    }
                )
                out += BoardItem.SectionHeader(i, if (searching) ctx.getString(R.string.blerp_results, title) else title, section.open)
                if (!section.open) return@forEachIndexed
                section.list.forEach { out += if (grid) BoardItem.Tile(it, i + 1) else BoardItem.Row(it, i + 1) }
                if (section.list.isEmpty() && section.loading) repeat(if (grid) 4 else 2) { out += BoardItem.Skeleton(100 * (i + 1) + it, !grid) }
                if (section.loading && section.list.isNotEmpty()) out += BoardItem.LoadingMore(i)
                if (section.failed) out += BoardItem.Retry(true, i)
            }
        }
        out += BoardItem.Spacer
        return out
    }

    override fun retry(more: Boolean) {
        if (board == null) {
            loadBoard()
            return
        }
        val s = sounds
        loadSounds(if (more && s is Sounds.Ready) s.page + 1 else 1)
    }

    override fun retrySection(index: Int) = loadSection(index)

    override fun toggleSection(index: Int) {
        sections.getOrNull(index)?.let { it.open = !it.open }
        render()
    }

    override fun scrollTop() {
        grid.scrollToPosition(0)
        chipsHidden = false
        renderChips()
    }

    override fun chooseCurrency(beets: Boolean) {
        beetsChosen = beets
    }

    private fun loadBoard() {
        val channelSlug = slug ?: return
        boardLoading = true
        boardFailed = false
        val gen = ++generation
        activity.lifecycleScope.launch {
            val found = runCatching {
                RustCore.call<BlerpBoard?>("blerp_channel", mapOf("slug" to channelSlug, "cookies" to cookies))
            }
            if (gen != generation || slug != channelSlug) return@launch
            boardLoading = false
            val b = found.getOrNull()
            if (b?.ownerId == null) {
                boardFailed = true
                render()
                return@launch
            }
            board = b
            if (b.signedIn) loginAsked = false
            activity.updateBlerpPointsBadge(b.points?.toInt())
            activity.updateBlerpManualRewardHint(b.showManualButton == true)
            renderHeader()
            loadSounds(1)
        }
        render()
    }

    /** The channel asked again (signed in or out on Blerp's page), the list with it. */
    private fun refreshLookup() {
        board = null
        sounds = Sounds.Idle
        list.clear()
        sections.clear()
        collections.clear()
        loadBoard()
    }

    private fun loadSounds(page: Int) {
        val b = board ?: return
        val owner = b.ownerId ?: return
        val gen = ++generation
        if (page == 1) {
            sounds = Sounds.Loading
            list.clear()
            sections.clear()
        } else (sounds as? Sounds.Ready)?.let {
            it.loadingMore = true
            it.moreFailed = false
        }
        if (screen == Screen.LIBRARY) {
            loadLibrary(page, gen)
            render()
            return
        }
        val search = query.trim()
        loadJob = activity.lifecycleScope.launch {
            val result = runCatching {
                RustCore.call<BlerpPage>(
                    "blerp_sounds",
                    mapOf(
                        "streamer_id" to owner,
                        "profile_id" to b.profileId,
                        "page" to page,
                        "per_page" to PER_PAGE,
                        "search" to search.ifEmpty { null },
                        "tab" to tab,
                        "visible_chips" to visibleChips().mapNotNull { it.key },
                        "url_key" to b.urlKey,
                        "streamer_name" to b.streamerName,
                        "cookies" to cookies
                    )
                )
            }
            if (gen != generation) return@launch
            soundsCame(page, result.map { (it.sounds.orEmpty()) to (it.hasNextPage == true) })
        }
        render()
    }

    private fun loadLibrary(page: Int, gen: Int) {
        val b = board ?: return
        val owner = b.ownerId
        val viewer = b.viewerId
        if (owner == null || viewer == null) {
            sounds = Sounds.Ready(page, false)
            render()
            return
        }
        val search = query.trim()
        loadJob = activity.lifecycleScope.launch {
            val result = runCatching {
                RustCore.call<BlerpLibraryPage>(
                    "blerp_library",
                    mapOf(
                        "filter" to libraryFilter,
                        "viewer_id" to viewer,
                        "streamer_id" to owner,
                        "profile_id" to b.profileId,
                        "page" to page - 1,
                        "search" to search.ifEmpty { null },
                        "url_key" to b.urlKey,
                        "streamer_name" to b.streamerName,
                        "cookies" to cookies
                    )
                )
            }
            if (gen != generation) return@launch
            result.getOrNull()?.let {
                if (page == 1) collections.clear()
                collections.addAll(it.collections.orEmpty())
            }
            soundsCame(page, result.map { (it.sounds.orEmpty()) to (it.hasNextPage == true) })
        }
    }

    private fun soundsCame(page: Int, result: Result<Pair<List<BlerpItem>, Boolean>>) {
        val got = result.getOrNull()
        if (got == null) {
            if (page > 1) (sounds as? Sounds.Ready)?.let {
                it.loadingMore = false
                it.moreFailed = true
            } else sounds = Sounds.Failed
            render()
            return
        }
        val (items, more) = got
        items.forEach { seen.addAll(it.kinds.orEmpty()) }
        // A sound a later page brings again is shown once (as the extension's grid).
        val have = if (page > 1) list.map { it.key }.toMutableSet() else mutableSetOf()
        if (page == 1) list.clear()
        items.filter { it.id != null && have.add(it.key) }.forEach { list += it }
        val ready = (sounds as? Sounds.Ready)?.takeIf { page > 1 } ?: Sounds.Ready(page, more)
        ready.page = page
        ready.more = more
        ready.loadingMore = false
        sounds = ready
        syncSections()
        render()
    }

    /** The curated sections the extension shows once the featured grid ran out. */
    private fun syncSections() {
        val s = sounds
        val done = s is Sounds.Ready && (!s.more || s.moreFailed)
        val searching = query.isNotBlank()
        val kinds = board?.takeIf { done && screen == Screen.HOME }
            ?.librarySections(tab, searching)
            ?.filter { !(searching && it == "sounds") }
            .orEmpty()
        if (sections.map { it.kind } != kinds) {
            val seed = (System.currentTimeMillis() % 1_000_000).toInt()
            sections.clear()
            kinds.forEach { sections += Section(it, if (it == "sounds") 0 else 1, seed) }
        }
        sections.forEachIndexed { i, section ->
            if (section.list.isEmpty() && section.next != null && !section.loading && !section.failed) loadSection(i)
        }
    }

    private fun moreSections() {
        val i = sections.indexOfFirst { it.open && it.next != null && !it.failed }
        if (i >= 0 && !sections[i].loading) loadSection(i)
    }

    private fun loadSection(index: Int) {
        val b = board ?: return
        val owner = b.ownerId ?: return
        val section = sections.getOrNull(index) ?: return
        val page = section.next ?: return
        section.loading = true
        section.failed = false
        val gen = generation
        val search = query.trim()
        activity.lifecycleScope.launch {
            val result = runCatching {
                RustCore.call<BlerpPage>(
                    "blerp_curated",
                    mapOf(
                        "kind" to section.kind,
                        "streamer_id" to owner,
                        "profile_id" to b.profileId,
                        "page" to page,
                        "search" to search.ifEmpty { null },
                        "seed" to section.seed,
                        "url_key" to b.urlKey,
                        "streamer_name" to b.streamerName,
                        "cookies" to cookies
                    )
                )
            }
            if (gen != generation || section !in sections) return@launch
            section.loading = false
            val got = result.getOrNull()
            if (got == null) {
                section.failed = true
            } else {
                val at = got.currentPage ?: page
                section.next = if (got.hasNextPage == true) at + 1 else null
                val have = section.list.map { it.key }.toMutableSet()
                got.sounds.orEmpty().filter { it.id != null && have.add(it.key) }.forEach { section.list += it }
            }
            render()
        }
        render()
    }

    override fun previewOf(item: BlerpItem): BlerpPreview = when {
        previewId == item.id && previewLoading -> BlerpPreview.LOADING
        previewId == item.id -> BlerpPreview.PLAYING
        previewFailed == item.id -> BlerpPreview.FAILED
        else -> BlerpPreview.NONE
    }

    /** Toggles a sound's preview; Blerp's CDN rejects plain players, so it's fetched via the app's client and played from memory. */
    override fun togglePreview(item: BlerpItem) {
        val same = previewId == item.id
        stopPreview()
        previewFailed = null
        if (same) {
            render()
            return
        }
        val url = item.audioUrl?.takeIf { it.isNotBlank() } ?: return
        val id = item.id ?: return
        previewId = id
        previewLoading = true
        render()
        activity.lifecycleScope.launch {
            val bytes = runCatching { uniffi.kciktv_mobile.fetchBytes(url) }.getOrNull()
                ?.takeIf { it.status.toInt() in 200..299 && it.bytes.isNotEmpty() && it.bytes[0] != '<'.code.toByte() }
                ?.bytes
            if (previewId != id) return@launch
            if (bytes == null) {
                previewId = null
                previewLoading = false
                previewFailed = id
                render()
                return@launch
            }
            val player = MediaPlayer()
            previewPlayer = player
            runCatching {
                player.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
                player.setDataSource(BytesSource(bytes))
                player.setVolume(previewVolume, previewVolume)
                player.setOnPreparedListener {
                    if (previewId == id) {
                        it.start()
                        previewLoading = false
                        render()
                    }
                }
                player.setOnCompletionListener {
                    if (previewId == id) {
                        stopPreview()
                        render()
                    }
                }
                player.setOnErrorListener { _, _, _ ->
                    if (previewId == id) {
                        stopPreview()
                        previewFailed = id
                        render()
                    }
                    true
                }
                player.prepareAsync()
            }.onFailure {
                stopPreview()
                previewFailed = id
                render()
            }
        }
    }

    private fun stopPreview() {
        previewPlayer?.let { runCatching { it.reset(); it.release() } }
        previewPlayer = null
        previewId = null
        previewLoading = false
    }

    private class BytesSource(private val bytes: ByteArray) : MediaDataSource() {
        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position >= bytes.size) return -1
            val n = min(size.toLong(), bytes.size - position).toInt()
            System.arraycopy(bytes, position.toInt(), buffer, offset, n)
            return n
        }

        override fun getSize() = bytes.size.toLong()
        override fun close() {}
    }

    /** Why the play button can't play now (the extension's order), with its longer reason; null when it can. */
    private fun blocked(item: BlerpItem): Pair<String, String?>? {
        val b = board
        val label = pointsLabel()
        val now = System.currentTimeMillis()
        if (!signedIn) return ctx.getString(R.string.blerp_login_to_play) to null
        if (sending == item.id) return ctx.getString(R.string.blerp_engaging) to null
        if (b != null) {
            val left = b.cooldownLeftSecs(now)
            if (left > 0) {
                val secs = { ms: Long? -> ((ms ?: 0L) / 1000.0).let { if (it % 1.0 == 0.0) it.toLong().toString() else it.toString() } }
                return ctx.getString(R.string.blerp_on_cooldown, left.toString()) to
                    ctx.getString(R.string.blerp_cooldown_tip, secs(b.channelCooldownMs), secs(b.userCooldownMs))
            }
            if (b.paused == true) return ctx.getString(R.string.blerp_paused) to null
            if (b.online == false) {
                return (if (b.own) ctx.getString(R.string.blerp_own_offline) else ctx.getString(R.string.blerp_offline, streamerName())) to null
            }
        }
        if (!item.isSound) return ctx.getString(R.string.blerp_beets_site) to ctx.getString(R.string.blerp_beets_only)
        val cost = item.pointsCost
        if (b == null || b.pointsOff || cost == null) return ctx.getString(R.string.blerp_points_turned_off, label) to null
        if (!item.playable) return ctx.getString(R.string.blerp_cant_play) to null
        item.rule?.let { rule ->
            if (rule.usedUp == true) return ctx.getString(R.string.blerp_used_up) to rule.usage
            val ready = rule.readyInSecs(now)
            if (ready > 0) return ctx.getString(R.string.blerp_ready_in, BlerpNumbers.cooldown(ready)) to null
        }
        val balance = b.points
        if (balance != null && balance < cost) return ctx.getString(R.string.blerp_balance_low, label) to null
        return null
    }

    /** Plays a sound on stream with the channel's points (only a sound: voices and videos take Beets). */
    private fun play(item: BlerpItem) {
        val b = board ?: return
        val owner = b.ownerId ?: return
        val id = item.id ?: return
        val cost = item.pointsCost ?: return
        if (sending != null || !item.isSound) return
        val session = cookies ?: return
        sending = id
        stopPreview()
        render()
        activity.lifecycleScope.launch {
            val result = runCatching {
                RustCore.call<BlerpPlayed>(
                    "blerp_play",
                    mapOf("streamer_id" to owner, "sound_id" to id, "cost" to cost, "cookies" to session)
                )
            }.getOrNull()
            sending = null
            if (result?.success == true) {
                val now = System.currentTimeMillis()
                b.points = result.points ?: b.points?.minus(cost)
                b.viewerShareAtMs = now
                b.channelShareAtMs = now
                activity.updateBlerpPointsBadge(b.points?.toInt())
                toast(ToastKind.SUCCESS, ctx.getString(R.string.blerp_played, item.title.orEmpty()))
                celebrate()
            } else {
                render()
                shake()
                toast(ToastKind.ERROR, result?.error?.takeIf { it.isNotBlank() } ?: ctx.getString(R.string.blerp_play_failed))
            }
            render()
        }
    }

    /** The confetti over the panel after a play, then back to the soundboard (as the extension). */
    private fun celebrate() {
        if (dialog == null) return
        confetti?.let { overlayBox.removeView(it) }
        val view = ImageView(ctx).apply {
            scaleType = ImageView.ScaleType.CENTER_CROP
            isClickable = false
            Glide.with(this).load(BlerpLook.CONFETTI_GIF).into(this)
        }
        confetti = view
        overlayBox.addView(view, 0, flp(MATCH, MATCH))
        main.postDelayed({
            if (confetti === view) {
                overlayBox.removeView(view)
                confetti = null
                if (screen == Screen.SOUND) go(back)
            }
        }, CELEBRATE_MS)
    }

    private fun shake() {
        val button = playButton ?: return
        val d = ctx.dp(6f).toFloat()
        ObjectAnimator.ofFloat(button, View.TRANSLATION_X, 0f, -d, d, -d * 0.6f, d * 0.6f, -d * 0.3f, 0f).apply {
            duration = 500
            start()
        }
    }

    /** A sound into (or out of) the favorites: nothing is spent. */
    private fun toggleSave(item: BlerpItem) {
        if (!signedIn) {
            toast(ToastKind.INFO, ctx.getString(R.string.blerp_must_login))
            return
        }
        val session = cookies ?: return
        if (saving != null) return
        val id = item.id ?: return
        val bite = item.assetId ?: id
        val save = item.saved != true
        saving = id
        render()
        activity.lifecycleScope.launch {
            val result = runCatching {
                RustCore.call<BlerpSaved>("blerp_save", mapOf("bite_id" to bite, "save" to save, "cookies" to session))
            }.getOrNull()
            saving = null
            if (result == null) {
                toast(ToastKind.ERROR, ctx.getString(R.string.blerp_save_failed))
            } else {
                val apply = { s: BlerpItem ->
                    if (s.id == id) {
                        s.saved = result.saved == true
                        result.saveCount?.let { s.saveCount = it }
                    }
                }
                list.forEach(apply)
                sections.forEach { it.list.forEach(apply) }
                current?.let(apply)
            }
            render()
        }
    }

    /** The channel's bonus (the gift button): points earned, nothing spent. */
    private fun claim() {
        val b = board ?: return
        val owner = b.ownerId ?: return
        val session = cookies ?: return
        if (claiming) return
        claiming = true
        renderFoot()
        activity.lifecycleScope.launch {
            val result = runCatching {
                RustCore.call<BlerpEarned>("blerp_claim", mapOf("owner_id" to owner, "cookies" to session))
            }.getOrNull()
            claiming = false
            if (result?.kind == "earned") {
                result.total?.let { b.points = it }
                b.showManualButton = result.showManualButton == true
                claimed = (result.added ?: 0L) to System.currentTimeMillis()
                activity.updateBlerpPointsBadge(b.points?.toInt())
                activity.updateBlerpManualRewardHint(b.showManualButton == true)
            } else {
                claimFailedAt = System.currentTimeMillis()
            }
            renderFoot()
            main.postDelayed({ renderFoot() }, 3_000)
        }
    }

    override fun openSite(url: String) {
        activity.openBlerpWebSheet(url)
    }

    private fun login() {
        loginAsked = true
        renderFoot()
        activity.openBlerpWebSheet(board?.loginUrl ?: LOGIN_URL)
    }

    private fun logout() {
        activity.prefs.savedBlerpCookies = null
        val manager = CookieManager.getInstance()
        listOf("https://blerp.com", "https://www.blerp.com", "https://api.blerp.com").forEach { site ->
            manager.getCookie(site)?.split(";")?.map { it.substringBefore("=").trim() }?.filter { it.isNotEmpty() }?.forEach { name ->
                manager.setCookie(site, "$name=; Max-Age=0; Path=/")
                manager.setCookie(site, "$name=; Max-Age=0; Path=/; Domain=.blerp.com")
            }
        }
        manager.flush()
        activity.cachedBlerpFragment?.let { if (it.isAdded) it.dismissAllowingStateLoss() }
        activity.cachedBlerpFragment = null
        activity.stopBlerpEarnTicker()
        screen = Screen.HOME
        refreshLookup()
        go(Screen.HOME)
    }

    private fun renderFoot() {
        if (dialog == null) return
        footBox.removeAllViews()
        if (screen == Screen.SOUND) {
            current?.let { footBox.addView(checkout(it), flp(MATCH, WRAP)) }
            return
        }
        // Signed out, the library has no foot (the extension's).
        if (!signedIn && screen == Screen.LIBRARY) return
        val foot = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(52f)
            setPadding(ctx.dp(8f), ctx.dp(3f), ctx.dp(10f), ctx.dp(3f))
            setBackgroundColor(BlerpLook.C9)
            elevation = ctx.dp(4f).toFloat()
        }
        foot.addView(footTab(R.drawable.ic_home, ctx.getString(R.string.blerp_home), screen == Screen.HOME) { go(Screen.HOME) })
        if (signedIn) {
            foot.addView(footTab(R.drawable.ic_heart_outline, ctx.getString(R.string.blerp_my_library), screen == Screen.LIBRARY) { go(Screen.LIBRARY) })
        }
        foot.addView(View(ctx), lp(0, 1, 1f))
        if (!signedIn) {
            foot.addView(loginButton(ctx, ctx.getString(if (loginAsked) R.string.blerp_finish_login else R.string.blerp_login)) {
                if (loginAsked) refreshLookup() else login()
            })
        } else {
            foot.addView(walletPill())
        }
        footBox.addView(foot, flp(MATCH, WRAP))
    }

    private fun footTab(iconRes: Int, label: String, on: Boolean, onClick: () -> Unit): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER
        minimumWidth = ctx.dp(60f)
        setPadding(ctx.dp(6f), ctx.dp(4f), ctx.dp(6f), ctx.dp(4f))
        alpha = if (on) 1f else 0.5f
        background = pressable(ctx, null, 8f)
        addView(icon(ctx, iconRes, 20f))
        addView(text(ctx, label, 12f, lines = 1).apply { setPadding(0, ctx.dp(2f), 0, 0) })
        setOnClickListener { onClick() }
    }

    /** The extension's wallet pill: credits, Beets, then the channel's points with the bonus to claim. */
    private fun walletPill(): View {
        val b = board
        val pill = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(36f)
            setPadding(ctx.dp(8f), ctx.dp(4f), ctx.dp(8f), ctx.dp(4f))
            background = pressable(ctx, rounded(ctx, if (screen == Screen.WALLET) BlerpLook.C6 else BlerpLook.C7, 8f, BlerpLook.white(0.08f)), 8f)
            setOnClickListener { go(Screen.WALLET) }
        }
        fun amount(value: String) = text(ctx, value, 13f, lines = 1).apply { setPadding(ctx.dp(3f), 0, ctx.dp(6f), 0) }
        val credits = b?.channelCredits ?: 0
        if (b?.creditsEnabled == true || credits > 0) {
            pill.addView(icon(ctx, R.drawable.ic_loyalty, 16f))
            pill.addView(amount(BlerpNumbers.compact(credits)))
        }
        pill.addView(mark(ctx, true, 18f))
        pill.addView(amount(b?.beets?.let { BlerpNumbers.compact(it) } ?: ctx.getString(R.string.blerp_get_beets)))
        if (b != null && !b.pointsOff) {
            pill.addView(View(ctx).apply { setBackgroundColor(BlerpLook.C5) }, lp(ctx.dp(1f), ctx.dp(18f)).apply { marginEnd = ctx.dp(6f) })
            val now = System.currentTimeMillis()
            val got = claimed?.takeIf { now - it.second < 3_000 }
            val failed = now - claimFailedAt < 3_000
            if (got != null) {
                pill.addView(text(ctx, ctx.getString(R.string.blerp_claimed_points, BlerpNumbers.grouped(got.first)), 11f, BlerpLook.SEAFOAM, bold = true).apply {
                    setPadding(0, 0, ctx.dp(5f), 0)
                })
            } else if ((b.showManualButton == true && b.canClaim == true) || failed) {
                val color = when {
                    failed -> BlerpLook.IBIS_RED
                    claiming -> BlerpLook.POPN_YELLOW
                    else -> BlerpLook.SEAFOAM
                }
                pill.addView(FrameLayout(ctx).apply {
                    background = pressable(ctx, rounded(ctx, color, 8f), 8f, light = false)
                    elevation = ctx.dp(2f).toFloat()
                    addView(icon(ctx, R.drawable.ic_gift, 18f, Color.BLACK), flp(ctx.dp(18f), ctx.dp(18f), Gravity.CENTER))
                    contentDescription = ctx.getString(if (failed) R.string.blerp_claim_live else R.string.blerp_claim_tip)
                    setOnClickListener { claim() }
                    setOnLongClickListener {
                        toast(ToastKind.INFO, contentDescription.toString())
                        true
                    }
                }, lp(ctx.dp(32f), ctx.dp(26f)).apply { marginEnd = ctx.dp(5f) })
            }
            pill.addView(mark(ctx, false, 18f))
            pill.addView(amount(BlerpNumbers.compact(b.points ?: 0)).apply { setPadding(ctx.dp(3f), 0, 0, 0) })
        }
        return pill
    }

    private fun soundHeader(item: BlerpItem): View {
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(BlerpLook.C9)
            setPadding(ctx.dp(4f), ctx.dp(2f), ctx.dp(4f), ctx.dp(4f))
        }
        row.addView(iconButton(ctx, R.drawable.ic_arrow_back, 22f, ctx.getString(R.string.blerp_home)) { goBack() })
        row.addView(text(ctx, ctx.getString(R.string.blerp_play_a_sound), 17f, semibold = true, lines = 1), lp(0, WRAP, 1f))
        lateinit var more: View
        more = iconButton(ctx, R.drawable.ic_more_vert, 22f, ctx.getString(R.string.blerp_more_options)) {
            val page = item.pageUrl ?: "${BlerpLook.SITE}/soundbites/${android.net.Uri.encode(item.id.orEmpty())}"
            PopupMenu(ctx, more).apply {
                menu.add(ctx.getString(R.string.blerp_view_on_blerp)).setOnMenuItemClickListener { openSite(page); true }
                menu.add(ctx.getString(R.string.blerp_copy_link)).setOnMenuItemClickListener {
                    (ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                        .setPrimaryClip(ClipData.newPlainText("Blerp", page))
                    toast(ToastKind.SUCCESS, ctx.getString(R.string.blerp_copied))
                    true
                }
                show()
            }
        }
        row.addView(more)
        return row
    }

    private fun soundScreen(item: BlerpItem): View {
        val column = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, ctx.dp(16f), 0, ctx.dp(16f))
        }
        if (sending == item.id) {
            column.addView(ImageView(ctx).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                Glide.with(this).load(BlerpLook.ENGAGING_GIF).into(this)
            }, lp(MATCH, ctx.dp(180f)).apply { topMargin = ctx.dp(24f) })
        } else {
            column.addView(BlerpRows.row(ctx, item, this, open = false, saveToggle = saveToggle(item)))
        }
        return ScrollView(ctx).apply {
            isFillViewport = true
            addView(column, FrameLayout.LayoutParams(MATCH, WRAP))
        }
    }

    /** The card's favorite toggle: how many saved it and the heart. */
    private fun saveToggle(item: BlerpItem): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, ctx.dp(8f), 0, 0)
        item.saveCount?.let { addView(text(ctx, ctx.getString(R.string.blerp_saves, BlerpNumbers.grouped(it)), 12f, BlerpLook.TEXT2).apply {
            setPadding(0, 0, ctx.dp(8f), 0)
        }) }
        val saved = item.saved == true
        addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(8f), ctx.dp(5f), ctx.dp(10f), ctx.dp(5f))
            background = pressable(ctx, rounded(ctx, BlerpLook.white(0.06f), 14f), 14f)
            alpha = if (saving == item.id) 0.5f else 1f
            addView(icon(ctx, if (saved) R.drawable.ic_heart_filled else R.drawable.ic_heart_outline, 16f, if (saved) BlerpLook.IBIS_RED else BlerpLook.TEXT2))
            addView(text(ctx, ctx.getString(if (saved) R.string.blerp_remove_favorite else R.string.blerp_add_favorite), 12f, BlerpLook.TEXT2).apply {
                setPadding(ctx.dp(5f), 0, 0, 0)
            })
            setOnClickListener { toggleSave(item) }
        })
    }

    /** The checkout in the foot's place: "Use Points" with what's left, and a play button that says why it can't play. */
    private fun checkout(item: BlerpItem): View {
        val b = board
        val label = pointsLabel()
        val balance = b?.points
        val cost = item.pointsCost
        val box = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(16f), ctx.dp(12f), ctx.dp(16f), ctx.dp(14f))
            background = GradientDrawable().apply {
                setColor(BlerpLook.C9)
                val r = ctx.dp(12f).toFloat()
                cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
            }
            elevation = ctx.dp(6f).toFloat()
        }
        if (payOpen) box.addView(currencies(item, label, balance, cost))

        // "Use Points" (the name bold), and under it what's left after, or how short it is.
        val use = ctx.getString(R.string.blerp_use, label)
        val useText = SpannableString(use).apply {
            val at = use.indexOf(label)
            if (at >= 0) {
                setSpan(StyleSpan(Typeface.BOLD), at, at + label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                setSpan(ForegroundColorSpan(Color.WHITE), at, at + label.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
        }
        val short = cost != null && balance != null && balance < cost
        val sub = when {
            signedIn && cost != null && balance != null && balance >= cost -> ctx.getString(R.string.blerp_n_left, BlerpNumbers.grouped(balance - cost))
            signedIn && cost != null && balance != null -> ctx.getString(R.string.blerp_not_enough, BlerpNumbers.grouped(balance))
            else -> null
        }
        val picker = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(48f)
            setPadding(ctx.dp(14f), ctx.dp(6f), ctx.dp(12f), ctx.dp(6f))
            background = pressable(ctx, rounded(ctx, BlerpLook.white(0.04f), 12f, BlerpLook.white(if (payOpen) 0.6f else 0.22f)), 12f)
            addView(mark(ctx, false, 20f))
            addView(LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(ctx.dp(10f), 0, ctx.dp(6f), 0)
                layoutParams = lp(0, WRAP, 1f)
                addView(text(ctx, useText, 14f, BlerpLook.white(0.62f), lines = 1))
                sub?.let { addView(text(ctx, it, 12f, if (short) BlerpLook.TOAST_ERROR else BlerpLook.white(0.62f), lines = 1).apply {
                    setPadding(0, ctx.dp(2f), 0, 0)
                }) }
            })
            addView(icon(ctx, R.drawable.ic_chevron_down, 16f).apply { rotation = if (payOpen) 180f else 0f })
            setOnClickListener {
                payOpen = !payOpen
                renderFoot()
            }
        }
        val pickRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, ctx.dp(4f), 0, ctx.dp(4f))
            addView(picker, lp(0, WRAP, 1f))
            // Signed out, the price shows beside it.
            if (!signedIn && cost != null) addView(LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(ctx.dp(10f), 0, 0, 0)
                addView(mark(ctx, false, 16f))
                addView(text(ctx, BlerpNumbers.grouped(cost), 14f, semibold = true).apply { setPadding(ctx.dp(4f), 0, 0, 0) })
            })
        }
        box.addView(pickRow)

        val reason = blocked(item)
        val sendingThis = sending == item.id
        val button = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            minimumHeight = ctx.dp(48f)
            setPadding(ctx.dp(12f), 0, ctx.dp(12f), 0)
            background = pressable(ctx, rounded(ctx, BlerpLook.NOT_BLACK, 12f), 12f, light = false)
            if (sendingThis) addView(spinner(ctx, 16f, Color.BLACK).apply { (layoutParams as LinearLayout.LayoutParams).marginEnd = ctx.dp(8f) })
            val words = reason?.first ?: ctx.getString(R.string.blerp_play_for, BlerpNumbers.grouped(cost ?: 0), label)
            addView(text(ctx, words, 15f, Color.BLACK, semibold = true).apply { gravity = Gravity.CENTER })
            alpha = if (reason == null) 1f else 0.5f
            setOnClickListener {
                if (reason == null) play(item)
                else if (!signedIn) login()
                else toast(ToastKind.INFO, reason.second ?: reason.first)
            }
            layoutParams = lp(MATCH, WRAP).apply { topMargin = ctx.dp(6f) }
        }
        playButton = button
        box.addView(button)
        return box
    }

    /** The currencies: points (the one here), Beets (shown, paid only on Blerp's own page). */
    private fun currencies(item: BlerpItem, label: String, balance: Long?, cost: Long?): View {
        val list = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(4f), ctx.dp(4f), ctx.dp(4f), ctx.dp(4f))
            background = rounded(ctx, BlerpLook.C8, 12f, BlerpLook.white(0.12f))
            layoutParams = lp(MATCH, WRAP).apply { bottomMargin = ctx.dp(8f) }
        }
        fun option(beets: Boolean, title: String, sub: String?, value: Long?, on: Boolean) = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(48f)
            setPadding(ctx.dp(12f), ctx.dp(4f), ctx.dp(12f), ctx.dp(4f))
            if (on) background = rounded(ctx, BlerpLook.white(0.08f), 10f)
            alpha = if (beets) 0.5f else 1f
            addView(mark(ctx, beets, 18f))
            addView(LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(ctx.dp(10f), 0, ctx.dp(8f), 0)
                layoutParams = lp(0, WRAP, 1f)
                addView(text(ctx, title, 13f, semibold = true, lines = 1))
                sub?.let { addView(text(ctx, it, 12f, BlerpLook.white(0.62f), lines = 2)) }
            })
            value?.let { addView(text(ctx, BlerpNumbers.grouped(it), 13f, semibold = true)) }
            if (on) addView(icon(ctx, R.drawable.ic_check, 16f).apply { (layoutParams as LinearLayout.LayoutParams).marginStart = ctx.dp(8f) })
            if (!beets) setOnClickListener {
                payOpen = false
                renderFoot()
            }
        }
        list.addView(option(false, label, balance?.takeIf { signedIn }?.let { ctx.getString(R.string.blerp_balance, BlerpNumbers.grouped(it)) }, cost, true))
        item.beetsCost?.let { list.addView(option(true, ctx.getString(R.string.blerp_beets), ctx.getString(R.string.blerp_beets_site), it, false)) }
        return list
    }

    private fun walletHeader(): View = FrameLayout(ctx).apply {
        setBackgroundColor(BlerpLook.C9)
        minimumHeight = ctx.dp(48f)
        addView(iconButton(ctx, R.drawable.ic_arrow_back, 22f, ctx.getString(R.string.blerp_home)) { go(Screen.HOME) },
            flp(WRAP, WRAP, Gravity.CENTER_VERTICAL or Gravity.START).apply { marginStart = ctx.dp(4f) })
        addView(text(ctx, ctx.getString(R.string.blerp_wallet_title), 16f, semibold = true), flp(WRAP, WRAP, Gravity.CENTER))
    }

    private fun walletScreen(): View {
        val column = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setBackgroundColor(BlerpLook.C10)
            setPadding(ctx.dp(16f), ctx.dp(24f), ctx.dp(16f), ctx.dp(40f))
        }
        val scroll = ScrollView(ctx).apply {
            isFillViewport = true
            setBackgroundColor(BlerpLook.C10)
            addView(column, FrameLayout.LayoutParams(MATCH, WRAP))
        }
        if (!signedIn) {
            column.addView(icon(ctx, R.drawable.ic_blerp_logo, 0f).apply {
                layoutParams = lp(ctx.dp(190f), ctx.dp(50f)).apply { topMargin = ctx.dp(20f); bottomMargin = ctx.dp(20f) }
            })
            column.addView(text(ctx, ctx.getString(R.string.blerp_wallet_signed_out, streamerName()), 15f).apply { gravity = Gravity.CENTER })
            column.addView(loginButton(ctx, ctx.getString(R.string.blerp_login)) { login() }.apply {
                layoutParams = lp(WRAP, WRAP).apply { topMargin = ctx.dp(28f) }
            })
            return scroll
        }
        val b = board
        val name = b?.signedInAs.orEmpty()
        val label = pointsLabel()
        val earns = b?.watchEarnOn == true
        column.addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(8f), ctx.dp(8f), ctx.dp(8f), ctx.dp(8f))
            background = pressable(ctx, null, 8f)
            addView(ImageView(ctx).apply {
                background = rounded(ctx, BlerpLook.C7, 100f, Color.WHITE)
                setPadding(ctx.dp(1f), ctx.dp(1f), ctx.dp(1f), ctx.dp(1f))
                Glide.with(this).load(b?.avatar ?: BlerpLook.NO_AVATAR).transform(CircleCrop()).into(this)
            }, lp(ctx.dp(36f), ctx.dp(36f)).apply { marginEnd = ctx.dp(10f) })
            addView(text(ctx, name, 15f, semibold = true, lines = 1))
            setOnClickListener { openSite("${BlerpLook.SITE}/u/${android.net.Uri.encode(name)}") }
        }, lp(MATCH, WRAP))

        val card = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(14f), ctx.dp(4f), ctx.dp(14f), ctx.dp(6f))
            background = rounded(ctx, BlerpLook.C7, 12f, BlerpLook.withAlpha(BlerpLook.C6, 0.45f))
            layoutParams = lp(MATCH, WRAP).apply { topMargin = ctx.dp(10f) }
        }
        var first = true
        fun row(iconView: View, title: String, sub: String, value: Long?) {
            if (!first) card.addView(View(ctx).apply { setBackgroundColor(BlerpLook.withAlpha(BlerpLook.C6, 0.45f)) }, lp(MATCH, ctx.dp(1f)))
            first = false
            card.addView(LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = ctx.dp(58f)
                addView(iconView)
                addView(LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(ctx.dp(12f), 0, ctx.dp(8f), 0)
                    layoutParams = lp(0, WRAP, 1f)
                    addView(text(ctx, title, 14f, semibold = true, lines = 1))
                    addView(text(ctx, sub, 12f, BlerpLook.C5).apply { setPadding(0, ctx.dp(2f), 0, 0) })
                })
                addView(text(ctx, BlerpNumbers.grouped(value ?: 0), 15f, semibold = true))
            })
        }
        row(
            mark(ctx, false, 20f), label,
            ctx.getString(
                when {
                    b?.pointsOff != false -> R.string.blerp_off_here
                    earns -> R.string.blerp_wallet_points_hint
                    else -> R.string.blerp_spend_here
                }
            ),
            b?.points
        )
        val beetsOff = b?.beetsDisabled == true
        if (!beetsOff || (b?.beets ?: 0) > 0) {
            row(mark(ctx, true, 20f), ctx.getString(R.string.blerp_beets),
                ctx.getString(if (beetsOff) R.string.blerp_off_here else R.string.blerp_beets_hint), b?.beets)
        }
        if (b?.creditsEnabled == true || (b?.channelCredits ?: 0) > 0) {
            row(icon(ctx, R.drawable.ic_loyalty, 20f, BlerpLook.C3), ctx.getString(R.string.blerp_channel_credits),
                ctx.getString(R.string.blerp_channel_credits_hint), b?.channelCredits)
        }
        val wallet = b?.wallet ?: 0
        if (wallet > 0) {
            row(icon(ctx, R.drawable.ic_store_shop_v2, 20f, BlerpLook.C3), ctx.getString(R.string.blerp_community_wallet),
                ctx.getString(R.string.blerp_community_hint), wallet)
        }
        card.addView(View(ctx).apply { setBackgroundColor(BlerpLook.withAlpha(BlerpLook.C6, 0.45f)) }, lp(MATCH, ctx.dp(1f)))
        card.addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(40f)
            addView(icon(ctx, R.drawable.ic_info, 14f, BlerpLook.TEXT2))
            addView(text(ctx, ctx.getString(R.string.blerp_what_are_these), 13f, BlerpLook.TEXT2).apply { setPadding(ctx.dp(6f), 0, 0, 0) }, lp(0, WRAP, 1f))
            addView(icon(ctx, R.drawable.ic_chevron_down, 14f, BlerpLook.TEXT2).apply { rotation = if (whatOpen) 180f else 0f })
            setOnClickListener {
                whatOpen = !whatOpen
                render()
            }
        })
        if (whatOpen) {
            fun para(title: String, body: String) = text(ctx, SpannableString("$title: $body").apply {
                setSpan(StyleSpan(Typeface.BOLD), 0, title.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                setSpan(ForegroundColorSpan(Color.WHITE), 0, title.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }, 13f, BlerpLook.TEXT2).apply {
                setLineSpacing(ctx.dp(3f).toFloat(), 1f)
                setPadding(0, 0, 0, ctx.dp(10f))
            }
            card.addView(para(label, ctx.getString(if (earns) R.string.blerp_what_points else R.string.blerp_what_points_spend, label)))
            card.addView(para(ctx.getString(R.string.blerp_beets), ctx.getString(R.string.blerp_what_beets)))
            if (wallet > 0) card.addView(para(ctx.getString(R.string.blerp_community_wallet), ctx.getString(R.string.blerp_what_wallet)))
        }
        column.addView(card)

        column.addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(0, ctx.dp(20f), 0, 0)
            addView(secondaryButton(ctx, R.drawable.ic_social_discord, ctx.getString(R.string.blerp_help)) {
                openSite("${BlerpLook.SITE}/contact")
            }, lp(0, WRAP, 1f).apply { marginEnd = ctx.dp(6f) })
            addView(secondaryButton(ctx, R.drawable.ic_logout, ctx.getString(R.string.blerp_log_out)) { logout() },
                lp(0, WRAP, 1f).apply { marginStart = ctx.dp(6f) })
        }, lp(MATCH, WRAP))
        return scroll
    }

    private fun openMenu() {
        if (menuView != null) return
        stopPreview()
        hideKeyboard()
        val overlay = FrameLayout(ctx).apply { isClickable = true }
        overlay.addView(View(ctx).apply {
            setBackgroundColor(BlerpLook.black(0.5f))
            setOnClickListener { closeMenu() }
        }, flp(MATCH, MATCH))
        val sheet = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BlerpLook.C9)
            elevation = ctx.dp(10f).toFloat()
            isClickable = true
        }
        sheet.addView(FrameLayout(ctx).apply {
            minimumHeight = ctx.dp(48f)
            addView(text(ctx, ctx.getString(R.string.blerp_menu), 16f, semibold = true), flp(WRAP, WRAP, Gravity.CENTER))
            addView(iconButton(ctx, R.drawable.ic_close, 20f, ctx.getString(R.string.close)) { closeMenu() },
                flp(WRAP, WRAP, Gravity.END or Gravity.CENTER_VERTICAL).apply { marginEnd = ctx.dp(4f) })
        })
        sheet.addView(divider())
        val items = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(8f), ctx.dp(6f), ctx.dp(8f), ctx.dp(6f))
        }
        val boardUrl = board?.url
        fun item(iconRes: Int, label: String, on: Boolean, external: Boolean, onClick: () -> Unit) = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(44f)
            setPadding(ctx.dp(12f), 0, ctx.dp(12f), 0)
            background = pressable(ctx, if (on) rounded(ctx, BlerpLook.white(0.1f), 8f) else null, 8f)
            addView(icon(ctx, iconRes, 20f, if (on) Color.WHITE else BlerpLook.TEXT2))
            addView(text(ctx, label, 14f, if (on) Color.WHITE else BlerpLook.TEXT2, semibold = true).apply { setPadding(ctx.dp(14f), 0, 0, 0) }, lp(0, WRAP, 1f))
            if (external) addView(icon(ctx, R.drawable.ic_link, 14f, BlerpLook.C5))
            setOnClickListener { onClick() }
        }
        // Blerp's own pages for the rest of its menu (rankings, walk-ons, …): they live on the soundboard.
        fun page(iconRes: Int, label: Int) = item(iconRes, ctx.getString(label), false, true) {
            closeMenu()
            boardUrl?.let { openSite(it) }
        }
        items.addView(item(R.drawable.ic_home, ctx.getString(R.string.blerp_home), screen == Screen.HOME || screen == Screen.SOUND, false) { go(Screen.HOME) })
        items.addView(page(R.drawable.ic_trophy, R.string.blerp_rankings))
        items.addView(page(R.drawable.ic_star, R.string.blerp_battle_pass))
        if (signedIn) items.addView(item(R.drawable.ic_heart_outline, ctx.getString(R.string.blerp_my_library), screen == Screen.LIBRARY, false) { go(Screen.LIBRARY) })
        items.addView(page(R.drawable.ic_celebration_popper_white, R.string.blerp_walk_on))
        items.addView(page(R.drawable.ic_sparkle, R.string.blerp_personalize))
        items.addView(page(R.drawable.ic_tv, R.string.blerp_media_share))
        items.addView(page(R.drawable.ic_favorite, R.string.blerp_suggestions))
        items.addView(item(R.drawable.ic_globe, ctx.getString(R.string.blerp_open_webview), false, true) {
            closeMenu()
            dialog?.dismiss()
            activity.openBlerpWebSheet()
        })
        sheet.addView(ScrollView(ctx).apply { addView(items) }, lp(MATCH, 0, 1f).apply { height = WRAP; weight = 0f })
        sheet.addView(divider())

        val settings = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(20f), ctx.dp(10f), ctx.dp(20f), ctx.dp(6f))
        }
        settings.addView(text(ctx, ctx.getString(R.string.blerp_settings).uppercase(), 11f, BlerpLook.C5, bold = true).apply {
            letterSpacing = 0.06f
            setPadding(0, 0, 0, ctx.dp(4f))
        })
        settings.addView(volumeRow())
        settings.addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(42f)
            addView(text(ctx, ctx.getString(R.string.blerp_layout), 14f, BlerpLook.TEXT2), lp(0, WRAP, 1f))
            val grid = gridView
            fun layoutButton(res: Int, on: Boolean, value: Boolean) = icon(ctx, res, 18f, if (on) Color.WHITE else BlerpLook.C5).apply {
                val pad = ctx.dp(7f)
                setPadding(pad, pad, pad, pad)
                layoutParams = lp(ctx.dp(34f), ctx.dp(32f))
                background = if (on) rounded(ctx, BlerpLook.white(0.14f), 6f) else null
                setOnClickListener {
                    prefs.edit { putBoolean(PREF_GRID, value) }
                    closeMenu()
                    openMenu()
                    render()
                }
            }
            addView(LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(ctx.dp(2f), ctx.dp(2f), ctx.dp(2f), ctx.dp(2f))
                background = rounded(ctx, BlerpLook.white(0.06f), 8f)
                addView(layoutButton(R.drawable.ic_view_grid, grid, true))
                addView(layoutButton(R.drawable.ic_view_list, !grid, false))
            })
        })
        sheet.addView(settings)
        sheet.addView(divider())
        sheet.addView(FrameLayout(ctx).apply {
            setPadding(ctx.dp(16f), ctx.dp(12f), ctx.dp(16f), ctx.dp(14f))
            addView(secondaryButton(ctx, null, "+  " + ctx.getString(R.string.blerp_create)) {
                closeMenu()
                openSite("${BlerpLook.SITE}/create")
            }, flp(MATCH, WRAP))
        })
        overlay.addView(sheet, flp(MATCH, WRAP, Gravity.TOP))
        overlayBox.addView(overlay, flp(MATCH, MATCH))
        menuView = overlay
        sheet.translationY = -ctx.dp(400f).toFloat()
        sheet.animate().translationY(0f).setDuration(300).setInterpolator(DecelerateInterpolator(2f)).start()
    }

    private fun closeMenu() {
        menuView?.let { overlayBox.removeView(it) }
        menuView = null
    }

    private fun divider() = View(ctx).apply {
        setBackgroundColor(BlerpLook.withAlpha(BlerpLook.C6, 0.45f))
        layoutParams = lp(MATCH, ctx.dp(1f))
    }

    /** The previews' volume: a mute button and its slider, remembered. */
    private fun volumeRow(): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = ctx.dp(42f)
        addView(text(ctx, ctx.getString(R.string.blerp_preview_volume), 14f, BlerpLook.TEXT2), lp(WRAP, WRAP))
        val volume = previewVolume
        lateinit var bar: SeekBar
        val mute = icon(ctx, if (volume == 0f) R.drawable.ic_volume_off else R.drawable.ic_volume_on, 18f).apply {
            val pad = ctx.dp(7f)
            setPadding(pad, pad, pad, pad)
            layoutParams = lp(ctx.dp(34f), ctx.dp(34f)).apply { marginStart = ctx.dp(6f) }
            background = pressable(ctx, null, 17f)
        }
        bar = SeekBar(ctx).apply {
            max = 100
            progress = (volume * 100).toInt()
            progressTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
            thumbTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar?, value: Int, fromUser: Boolean) {
                    val v = value / 100f
                    previewPlayer?.setVolume(v, v)
                    mute.setImageResource(if (value == 0) R.drawable.ic_volume_off else R.drawable.ic_volume_on)
                }

                override fun onStartTrackingTouch(seekBar: SeekBar?) {}
                override fun onStopTrackingTouch(seekBar: SeekBar?) {
                    prefs.edit { putFloat(PREF_VOLUME, (seekBar?.progress ?: 100) / 100f) }
                }
            })
        }
        mute.setOnClickListener {
            val now = bar.progress
            val next = if (now > 0) {
                prefs.edit { putFloat(PREF_UNMUTED, now / 100f) }
                0
            } else (prefs.getFloat(PREF_UNMUTED, 1f) * 100).toInt().coerceAtLeast(10)
            bar.progress = next
            prefs.edit { putFloat(PREF_VOLUME, next / 100f) }
        }
        addView(mute)
        addView(bar, lp(0, WRAP, 1f))
    }

    private var toastSeq = 0

    private fun toast(kind: ToastKind, message: String) {
        if (dialog == null) return
        toastView?.let { overlayBox.removeView(it) }
        val (accent, label, iconRes) = when (kind) {
            ToastKind.SUCCESS -> Triple(BlerpLook.TOAST_OK, R.string.blerp_toast_success, R.drawable.ic_check)
            ToastKind.ERROR -> Triple(BlerpLook.TOAST_ERROR, R.string.blerp_toast_action, R.drawable.ic_error)
            ToastKind.INFO -> Triple(BlerpLook.TOAST_INFO, R.string.blerp_toast_heads_up, R.drawable.ic_info)
        }
        val card = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = ctx.dp(54f)
            setPadding(ctx.dp(12f), ctx.dp(10f), ctx.dp(6f), ctx.dp(10f))
            background = GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                intArrayOf(BlerpLook.withAlpha(BlerpLook.C8, 0.98f), BlerpLook.withAlpha(BlerpLook.C9, 0.97f))
            ).apply {
                cornerRadius = ctx.dp(12f).toFloat()
                setStroke(ctx.dp(1f), BlerpLook.withAlpha(accent, 0.38f))
            }
            elevation = ctx.dp(12f).toFloat()
            isClickable = true
            addView(FrameLayout(ctx).apply {
                background = rounded(ctx, BlerpLook.withAlpha(accent, 0.16f), 100f)
                addView(icon(ctx, iconRes, 16f, accent), flp(ctx.dp(16f), ctx.dp(16f), Gravity.CENTER))
            }, lp(ctx.dp(30f), ctx.dp(30f)))
            addView(LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(ctx.dp(10f), 0, ctx.dp(6f), 0)
                addView(text(ctx, ctx.getString(label).uppercase(), 11f, accent, bold = true))
                addView(text(ctx, message, 13f, semibold = true).apply { setPadding(0, ctx.dp(3f), 0, 0) })
            }, lp(0, WRAP, 1f))
            addView(iconButton(ctx, R.drawable.ic_close, 14f, ctx.getString(R.string.close)) { hideToast() }.apply {
                imageTintList = android.content.res.ColorStateList.valueOf(BlerpLook.white(0.7f))
            })
        }
        val frame = FrameLayout(ctx).apply {
            addView(card, flp(MATCH, WRAP))
            addView(View(ctx).apply { background = rounded(ctx, accent, 2f) },
                flp(ctx.dp(4f), MATCH).apply { setMargins(0, ctx.dp(8f), 0, ctx.dp(8f)) })
        }
        val bottom = if (screen == Screen.SOUND) footBox.height + ctx.dp(10f) else footBox.height + ctx.dp(12f)
        overlayBox.addView(frame, flp(MATCH, WRAP, Gravity.BOTTOM).apply { setMargins(ctx.dp(12f), 0, ctx.dp(12f), bottom) })
        frame.alpha = 0f
        frame.animate().alpha(1f).setDuration(180).start()
        toastView = frame
        val seq = ++toastSeq
        main.postDelayed({ if (seq == toastSeq) hideToast() }, TOAST_MS)
    }

    private fun hideToast() {
        toastView?.let { overlayBox.removeView(it) }
        toastView = null
    }

    /** Cooldowns count down on screen: redrawn each second while one shows. */
    private fun startTicker() {
        val shown = dialog ?: return
        main.postDelayed(object : Runnable {
            override fun run() {
                if (dialog !== shown || !shown.isShowing) return
                val now = System.currentTimeMillis()
                when (screen) {
                    Screen.SOUND -> if ((board?.cooldownLeftSecs(now) ?: 0) > 0 || (current?.rule?.readyInSecs(now) ?: 0) > 0) renderFoot()
                    Screen.HOME, Screen.LIBRARY -> {
                        val first = layout.findFirstVisibleItemPosition()
                        val last = layout.findLastVisibleItemPosition()
                        if (first >= 0 && (first..last).any { i ->
                                (adapter.items.getOrNull(i) as? BoardItem.Tile)?.item?.rule?.let { it.readyInSecs(now) > 0 || it.readyInSecs(now - 1000) > 0 } == true
                            }) adapter.notifyItemRangeChanged(first, last - first + 1)
                    }
                    Screen.WALLET -> {}
                }
                main.postDelayed(this, 1_000)
            }
        }, 1_000)
    }

    private fun hideKeyboard() {
        if (!::searchField.isInitialized) return
        searchField.clearFocus()
        (ctx.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).hideSoftInputFromWindow(searchField.windowToken, 0)
    }

    private companion object {
        const val PREFS = "blerp_panel"
        const val PREF_GRID = "grid"
        const val PREF_VOLUME = "volume"
        const val PREF_UNMUTED = "unmuted"
        const val PER_PAGE = 12
        const val SEARCH_DELAY_MS = 250L
        const val CELEBRATE_MS = 4_600L
        const val TOAST_MS = 5_000L
        const val LOGIN_URL = "https://blerp.com/login?returnTo=/soundboard-browser-extension-return"
        val LIBRARY_FILTERS = listOf(
            "all" to R.string.blerp_tab_all,
            "favorites" to R.string.blerp_favorites,
            "creations" to R.string.blerp_creations,
            "collections" to R.string.blerp_collections,
            "videos" to R.string.blerp_videos,
            "voices" to R.string.blerp_voices
        )
    }
}
