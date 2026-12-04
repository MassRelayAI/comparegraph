package app

@Composable
fun AppNav(navController: NavHostController) {
    NavHost(navController = navController, startDestination = "home") {
        composable("home") {
            HomeScreen(onOpen = { id -> navController.navigate("detail/$id") })
        }
        composable("detail/{id}") { backStackEntry ->
            DetailScreen()
        }
        composable(route = "settings") {
            SettingsScreen()
        }
    }
}
