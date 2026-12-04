import { createNativeStackNavigator } from "@react-navigation/native-stack";
import { createBottomTabNavigator } from "@react-navigation/bottom-tabs";
import { HomeScreen } from "./HomeScreen";
import { DetailsScreen } from "./DetailsScreen";
import { InboxScreen } from "./InboxScreen";
const Stack = createNativeStackNavigator();
const Tab = createBottomTabNavigator();
export function Root() {
  return (
    <Stack.Navigator>
      <Stack.Screen name="Home" component={HomeScreen} />
      <Stack.Screen name="Details" component={DetailsScreen} />
      <Tab.Screen name="Inbox" component={InboxScreen} />
    </Stack.Navigator>
  );
}
