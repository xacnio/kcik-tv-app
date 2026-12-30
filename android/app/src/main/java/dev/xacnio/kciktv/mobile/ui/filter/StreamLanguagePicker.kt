package dev.xacnio.kciktv.mobile.ui.filter

import android.text.Editable
import android.text.TextWatcher
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.CheckedTextView
import android.widget.TextView
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.bottomsheet.BottomSheetBehavior
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet
import java.util.Locale

object StreamLanguagePicker {

    private data class Language(val code: String, val name: String)

    private fun languages(activity: MobilePlayerActivity): List<Language> {
        val codes = activity.resources.getStringArray(R.array.stream_language_codes)
        val names = activity.resources.getStringArray(R.array.stream_language_names)
        return codes.zip(names).map { (c, n) -> Language(c, n) }
    }

    /** "All languages", "Türkçe", "Türkçe, English" or "Türkçe, English +2". */
    fun summary(activity: MobilePlayerActivity, selected: Set<String>): String {
        if (selected.isEmpty()) return activity.getString(R.string.filter_all_languages)
        val all = languages(activity)
        val names = all.filter { it.code in selected }.map { it.name } +
            selected.filter { code -> all.none { it.code == code } }
        return when {
            names.isEmpty() -> activity.getString(R.string.filter_all_languages)
            names.size <= 2 -> names.joinToString(", ")
            else -> "${names[0]}, ${names[1]} +${names.size - 2}"
        }
    }

    /** [onApplied] runs once after the picker saves a different set of languages. */
    fun bindRow(activity: MobilePlayerActivity, sheet: View, onApplied: () -> Unit) {
        val row = sheet.findViewById<View>(R.id.languageRow) ?: return
        val summaryView = sheet.findViewById<TextView>(R.id.languageSummary)
        summaryView?.text = summary(activity, activity.prefs.streamLanguages)
        row.setOnClickListener {
            show(activity) {
                summaryView?.text = summary(activity, activity.prefs.streamLanguages)
                onApplied()
            }
        }
    }

    fun show(activity: MobilePlayerActivity, onApplied: () -> Unit = {}) {
        val view = LayoutInflater.from(activity).inflate(R.layout.bottom_sheet_language_picker, null)
        val dialog = GlassSheet.dialog(activity)
        dialog.setContentView(view)
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true

        val initial = activity.prefs.streamLanguages
        val selected = initial.toMutableSet()
        val all = languages(activity)
        // Chosen first; the order stays fixed while the sheet is open so rows don't jump under the finger.
        val ordered = all.filter { it.code in selected } + all.filter { it.code !in selected }

        val list = view.findViewById<RecyclerView>(R.id.languageList)
        val empty = view.findViewById<TextView>(R.id.languageEmpty)
        val count = view.findViewById<TextView>(R.id.languageCount)
        val search = view.findViewById<TextView>(R.id.languageSearch)
        val clear = view.findViewById<TextView>(R.id.languageClear)
        val apply = view.findViewById<View>(R.id.languageApply)

        val dm = activity.resources.displayMetrics
        list.layoutParams = list.layoutParams.apply { height = (dm.heightPixels * 0.5f).toInt() }

        fun refreshCount() {
            count.text = if (selected.isEmpty()) {
                activity.getString(R.string.filter_all_languages)
            } else {
                activity.getString(R.string.filter_selected_count, selected.size)
            }
            clear.isEnabled = selected.isNotEmpty()
            clear.alpha = if (selected.isEmpty()) 0.4f else 1f
        }

        val adapter = object : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
            var items: List<Language> = ordered

            override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
                val row = LayoutInflater.from(parent.context).inflate(R.layout.item_language_option, parent, false)
                return object : RecyclerView.ViewHolder(row) {}
            }

            override fun getItemCount() = items.size

            override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
                val lang = items[position]
                val row = holder.itemView as CheckedTextView
                row.text = lang.name
                row.isChecked = lang.code in selected
                row.setOnClickListener {
                    if (!selected.remove(lang.code)) selected.add(lang.code)
                    row.isChecked = lang.code in selected
                    refreshCount()
                }
            }
        }
        list.layoutManager = LinearLayoutManager(activity)
        list.adapter = adapter
        list.itemAnimator = null

        search.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(s: Editable?) {
                val q = s?.toString()?.trim()?.lowercase(Locale.getDefault()).orEmpty()
                adapter.items = if (q.isEmpty()) ordered else ordered.filter {
                    it.name.lowercase(Locale.getDefault()).contains(q) || it.code.startsWith(q)
                }
                @Suppress("NotifyDataSetChanged")
                adapter.notifyDataSetChanged()
                val none = adapter.items.isEmpty()
                empty.visibility = if (none) View.VISIBLE else View.GONE
                list.visibility = if (none) View.GONE else View.VISIBLE
            }
        })

        clear.setOnClickListener {
            selected.clear()
            @Suppress("NotifyDataSetChanged")
            adapter.notifyDataSetChanged()
            refreshCount()
        }

        apply.setOnClickListener {
            dialog.dismiss()
            if (selected != initial) {
                activity.prefs.streamLanguages = selected.toSet()
                onApplied()
            }
        }

        refreshCount()
        dialog.show()
    }
}
