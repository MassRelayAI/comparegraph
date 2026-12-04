import express from "express";
const app = express();
function listRooms(req, res) { res.json([]); }
function getRoom(req, res) { res.json({}); }
function joinRoom(req, res) { res.json({}); }
app.get("/api/rooms", listRooms);
app.get("/api/rooms/:id", getRoom);
app.post("/api/rooms/:id/join", joinRoom);
