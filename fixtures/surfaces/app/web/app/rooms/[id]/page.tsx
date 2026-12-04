export default function Room() {
  return <button onClick={() => fetch(`/api/rooms/${1}/join`, { method: "POST" })}>Join</button>;
}
