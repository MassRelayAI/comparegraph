package shared

import androidx.lifecycle.ViewModel

class RoomsViewModel : ViewModel() {
    val rooms = listOf<String>()
}

class SettingsViewModel {
    val theme = "light"
}
