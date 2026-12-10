package ovh.kweb.mail.ui

import android.app.Application
import android.os.Bundle
import androidx.lifecycle.HasDefaultViewModelProviderFactory
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.SAVED_STATE_REGISTRY_OWNER_KEY
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.VIEW_MODEL_STORE_OWNER_KEY
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.enableSavedStateHandles
import androidx.lifecycle.viewmodel.CreationExtras
import androidx.lifecycle.viewmodel.MutableCreationExtras
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import ovh.kweb.mail.accounts.AccountSession
import ovh.kweb.mail.ui.accounts.AccountViewModelFactory

/**
 * One [ViewModelStore] per route on the back stack, for screens whose state must live exactly as
 * long as the screen is on the stack: it survives a rotation (the owner of this object does) and
 * is cleared once the route is gone. Without it every visit would leave a view model behind in the
 * activity's own store.
 *
 * The owner hands out the application too: a plain `viewModel()` under it must be able to build
 * a view model that takes the [Application], as it can under the activity. Without that, a screen
 * with such a view model crashes when it opens.
 *
 * Each route also has its own saved state, as a screen of the Navigation library has: a view model can take a
 * [SavedStateHandle] ([savedHandle]) whose values outlive the end of the process. The app's view model writes them
 * with the back stack ([save]) and gives them back after a restart ([restore]).
 */
class ScreenStores(private val app: Application) {
    private val stores = HashMap<Route, Entry>()

    /** Saved state of routes after a restart, given to each route's store when it is first made. */
    private val restored = HashMap<Route, Bundle>()

    /** The account whose screens these are; a plain `viewModel()` under an owner builds view models for it. */
    var session: AccountSession? = null

    private inner class Entry(state: Bundle?) : ViewModelStoreOwner, HasDefaultViewModelProviderFactory, SavedStateRegistryOwner {
        override val viewModelStore = ViewModelStore()
        private val registry = LifecycleRegistry(this)
        private val controller = SavedStateRegistryController.create(this)

        init {
            controller.performAttach()
            controller.performRestore(state)
            enableSavedStateHandles()
            registry.currentState = Lifecycle.State.CREATED
        }

        override val lifecycle: Lifecycle get() = registry
        override val savedStateRegistry: SavedStateRegistry get() = controller.savedStateRegistry
        override val defaultViewModelProviderFactory: ViewModelProvider.Factory
            get() = session?.let { AccountViewModelFactory(app, it) } ?: ViewModelProvider.AndroidViewModelFactory.getInstance(app)
        override val defaultViewModelCreationExtras: CreationExtras
            get() = MutableCreationExtras().apply {
                set(ViewModelProvider.AndroidViewModelFactory.APPLICATION_KEY, app)
                set(SAVED_STATE_REGISTRY_OWNER_KEY, this@Entry)
                set(VIEW_MODEL_STORE_OWNER_KEY, this@Entry)
            }

        fun save(): Bundle = Bundle().also { controller.performSave(it) }

        fun clear() {
            viewModelStore.clear()
            registry.currentState = Lifecycle.State.DESTROYED
        }
    }

    /** The store owner of [route]; the same one for as long as the route is on the stack. */
    fun owner(route: Route): ViewModelStoreOwner = stores.getOrPut(route) { Entry(restored.remove(route)) }

    private var held: Set<Route> = emptySet()
    private var lastStack: List<Route> = emptyList()

    /**
     * The routes on screen right now: a route that left the stack keeps its store while it is still
     * animating away, so that its screen does not build a new view model (and read again) in a store
     * nobody clears. Called again once the change has ended, which clears it.
     */
    fun hold(routes: Set<Route>) {
        held = routes
        retain(lastStack)
    }

    /** Clears the stores of routes that are not in [stack] any more (and not still on screen). */
    fun retain(stack: List<Route>) {
        lastStack = stack
        val gone = stores.keys.filter { it !in stack && it !in held }
        for (route in gone) stores.remove(route)?.clear()
    }

    /** The saved state of [route] to keep beyond the process: its store's, or what was given back and not used yet. */
    fun save(route: Route): Bundle? = stores[route]?.save() ?: restored[route]

    /** After a restart: the saved state of each route, given to its store when the route's screen first asks for it. */
    fun restore(states: Map<Route, Bundle>) {
        restored.clear()
        restored.putAll(states)
    }

    fun clear() {
        stores.values.forEach { it.clear() }
        stores.clear()
        restored.clear()
    }
}

/** The [SavedStateHandle] of a view model made under a route's store; null under an owner without saved state. */
fun CreationExtras.savedHandle(): SavedStateHandle? =
    if (this[SAVED_STATE_REGISTRY_OWNER_KEY] != null && this[VIEW_MODEL_STORE_OWNER_KEY] != null) createSavedStateHandle() else null
