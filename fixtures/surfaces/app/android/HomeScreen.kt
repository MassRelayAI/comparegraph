package app

@Composable
fun HomeScreen(onOpen: (Int) -> Unit, nav: NavController) {
    val vm: RoomsViewModel = viewModel()
    Button(onClick = { nav.navigate("settings") }) { Text("Settings") }
}

@Composable
fun DetailScreen() {
    Text("detail")
}

@Composable
fun SettingsScreen(vm: SettingsViewModel = SettingsViewModel()) {
    Text("settings")
}
