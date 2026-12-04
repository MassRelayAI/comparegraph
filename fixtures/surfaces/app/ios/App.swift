import SwiftUI

struct RootView: View {
    var body: some View {
        TabView {
            HomeView()
                .tabItem { Label("Home", systemImage: "house") }
            SettingsView()
                .tabItem { Label("Settings", systemImage: "gear") }
        }
    }
}

struct HomeView: View {
    @StateObject private var model = RoomsViewModel()
    var body: some View {
        NavigationStack {
            List {
                NavigationLink(destination: DetailView()) {
                    Text("Detail")
                }
                Button("Rooms") { }
            }
            .navigationDestination(for: Room.self) { room in
                RoomView(room: room)
            }
        }
    }
}

struct DetailView: View {
    var body: some View { Text("detail") }
}
struct SettingsView: View {
    var body: some View { Text("settings") }
}
struct RoomView: View {
    let room: Room
    var body: some View { Text("room") }
}
struct Badge: View {
    var body: some View { Text("b") }
}
