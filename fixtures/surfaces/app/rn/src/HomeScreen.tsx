export function HomeScreen({ navigation }) {
  return <Button title="Open" onPress={() => navigation.navigate("Details", { id: 1 })} />;
}
