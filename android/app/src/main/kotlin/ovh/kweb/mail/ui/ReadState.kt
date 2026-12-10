package ovh.kweb.mail.ui

/**
 * What a screen knows about a value that lives in the core: not read yet, the read failed, or the value as the core gave it.
 * A screen shows a value only as [Ready]; a failed read is never drawn as a default or as empty.
 */
sealed interface Read<out T> {
    data object Loading : Read<Nothing>
    data object Failed : Read<Nothing>
    data class Ready<T>(val value: T) : Read<T>

    /** The value, or null while it is not known. */
    val valueOrNull: T? get() = (this as? Ready<T>)?.value

    companion object {
        fun <T> of(result: Result<T>): Read<T> = result.fold({ Ready(it) }, { Failed })
    }
}
