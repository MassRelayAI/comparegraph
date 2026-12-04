import { Link, router } from "expo-router";
export default function Feed() {
  return (
    <>
      <Link href="/settings">Settings</Link>
      <Button onPress={() => router.push(`/profile/${"42"}`)} title="Me" />
    </>
  );
}
