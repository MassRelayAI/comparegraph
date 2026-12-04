import { useRouter } from "next/navigation";
export default function Rooms() {
  const router = useRouter();
  const load = () => fetch("/api/rooms");
  return <button onClick={() => router.push("/rooms/7")}>Open</button>;
}
