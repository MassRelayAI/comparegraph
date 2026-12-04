export function DetailsScreen({ navigation }) {
  const join = () => fetch("/api/rooms/1/join", { method: "POST" });
  return <Button title="Back" onPress={() => navigation.navigate("Home")} />;
}
