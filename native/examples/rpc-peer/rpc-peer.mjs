#!/usr/bin/env node
/**
 * A full GenosDB peer from Node — no linking, no FFI, no native addon.
 *
 * Spawns `genosdb serve --rpc` and speaks line-delimited JSON-RPC over its
 * stdio. The ~20 lines up to `call()` are the whole integration; every
 * language that can spawn a process and read lines has this.
 *
 *   GENOSDB_BIN=/path/to/genosdb node rpc-peer.mjs "buy milk"
 *
 * Joins the same `todoList` room as examples/todolist.html — the task you
 * pass appears in every open browser page.
 */
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'

const bin = process.env.GENOSDB_BIN ?? 'genosdb'
const text = process.argv[2] ?? 'hello from Node via RPC'

const peer = spawn(bin, ['--db', 'todoList', 'serve', '--rpc'], {
  stdio: ['pipe', 'pipe', 'ignore'],
})
peer.on('error', (e) => {
  console.error(`could not start ${bin}: ${e.message} (set GENOSDB_BIN)`)
  process.exit(1)
})

/** One in-flight request per id; pushes (lines with `event`) interleave. */
let nextId = 1
const pending = new Map()
const send = (message) => peer.stdin.write(`${JSON.stringify(message)}\n`)
const call = (method, params) =>
  new Promise((resolve) => {
    const id = nextId++
    pending.set(id, resolve)
    send({ id, method, params })
  })

createInterface({ input: peer.stdout }).on('line', (line) => {
  const message = JSON.parse(line)
  if (message.id && pending.has(message.id)) {
    pending.get(message.id)(message)
    pending.delete(message.id)
  } else if (message.event === 'ready') {
    ready()
  } else if (message.event) {
    console.log(`· event: ${line}`)
  }
})

async function ready() {
  // The room's task shape, createdAt included — the examples' canonical
  // sort field (the engine orders the browser lists by it).
  const put = await call('put', {
    value: { text, completed: false, createdAt: Date.now() },
  })
  console.log(`· task written: ${put.result.id} (watch it appear in todolist.html)`)

  // The RPC's map takes a filter; sorting is ours, same order as the pages.
  const map = await call('map', {})
  const tasks = (map.result.results ?? []).sort(
    (a, b) => (a.value.createdAt ?? 0) - (b.value.createdAt ?? 0),
  )
  console.log('· the list:')
  for (const task of tasks) {
    console.log(`  [${task.value.completed ? 'x' : ' '}] ${task.value.text}`)
  }
  console.log('· live events now (peer-join / peer-leave) — Ctrl-C to leave')
}

console.log('· joining "todoList" through the published relays…')
process.on('SIGINT', () => {
  peer.kill()
  process.exit(0)
})
