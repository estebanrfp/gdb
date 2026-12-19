#!/usr/bin/env node
/**
 * GenosDB conformance vectors — an independent verifier.
 *
 * Proves spec ⇔ vectors: every value in this folder is re-derived from CRYPTOGRAPHY.md alone,
 * with WebCrypto (HKDF, AES-GCM), @noble/curves (secp256k1), @noble/hashes (keccak-256),
 * @noble/post-quantum (ML-KEM-768, FIPS 203) and
 * node:zlib; MessagePack is read here from its specification — no GenosDB code, no ethers. The vectors themselves were
 * produced by executing the reference engine with public test keys; meta.json pins the SHA-256
 * of the dist/ files it ran beside, so the bundle you hold can be bound to them.
 *
 * Run:  node tests/vectors/verify.mjs [--dist <dir>]      (Node 20 or later)
 *       after `npm install` in a clone, or with `@noble/curves`, `@noble/hashes` and
 *       `@noble/post-quantum` installed beside this folder. `--dist` points at an extracted tarball's dist/
 *       (default: ../../dist). One line per check; exit code 1 on any difference.
 *
 * Sections replayed: §3.2 §3.3 §4.1 §4.3 §4.4 §5.1 §5.2 §6.1 §6.5 §7.2 §7.3 §7.5 §7.6 §13, and the
 * harvest-now-decrypt-later claim of §7.6: from the private key alone — what a quantum adversary
 * recovers from any public key — neither envelope (v3, v4) nor the v4 field opens. Not replayed here:
 * the private key's BIP-32 path from the seed (§3.1; tests/vectors/verify.html proves phrase → key
 * through the bundle) and §6.2 (no vector).
 */
import { existsSync, readFileSync } from "node:fs"
import { createHash } from "node:crypto"
import { inflateSync } from "node:zlib"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { secp256k1 } from "@noble/curves/secp256k1.js"
import { keccak_256 } from "@noble/hashes/sha3.js"
import { ml_kem768 } from "@noble/post-quantum/ml-kem.js"

const DIR = dirname(fileURLToPath(import.meta.url))
const distArg = process.argv.indexOf("--dist")
const DIST = distArg > 0 ? resolve(process.cwd(), process.argv[distArg + 1]) : resolve(DIR, "../../dist")
const subtle = globalThis.crypto?.subtle
if (!subtle) throw new Error("Node 20 or later is required: this verifier uses WebCrypto for HKDF and AES-GCM")
const load = (file) => JSON.parse(readFileSync(resolve(DIR, file), "utf8"))

let passed = 0, failed = 0
const check = (name, ok, detail = "") => { ok ? passed++ : failed++; console.log(`${ok ? "✓" : "✗"} ${name}${ok || !detail ? "" : ` — ${detail}`}`) }
const throws = async (fn) => { try { await fn(); return false } catch { return true } }
const attempt = async (fn) => { try { return await fn() } catch (e) { return `threw: ${e.message}` } } // a failure is a ✗ line, never a crash

// ── bytes ──
const bytes = (h) => Uint8Array.from((h.startsWith("0x") ? h.slice(2) : h).match(/../g) ?? [], (b) => parseInt(b, 16))
const hex = (u8) => `0x${Array.from(u8, (b) => b.toString(16).padStart(2, "0")).join("")}`
const utf8 = (s) => new TextEncoder().encode(s)
const cat = (...parts) => { const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0)); let o = 0; for (const p of parts) { out.set(p, o); o += p.length } return out }

// §4.1 — keys sorted recursively (UTF-16 code units; integer-like keys first, as JS orders them), JSON.stringify.
const sortKeys = (v) => Array.isArray(v) ? v.map(sortKeys) : v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys(v[k])])) : v
const canonical = (v) => JSON.stringify(sortKeys(v))
const eq = (a, b) => canonical(a) === canonical(b)

// §3.2 — address = EIP55(last 20 bytes of keccak256(uncompressed public key without 0x04)).
const eip55 = (lower40) => { const h = hex(keccak_256(utf8(lower40))).slice(2); return `0x${[...lower40].map((c, i) => parseInt(h[i], 16) >= 8 ? c.toUpperCase() : c).join("")}` }
const addressOf = (pub) => eip55(hex(keccak_256(secp256k1.Point.fromBytes(pub).toBytes(false).slice(1)).slice(-20)).slice(2))

// §4.3 — EIP-191 digest; deterministic ECDSA (RFC 6979, low s), 65 bytes r ‖ s ‖ v with v ∈ {27, 28}.
const eip191 = (message) => keccak_256(cat(utf8(`\x19Ethereum Signed Message:\n${message.length}`), message))
const sign = (digest, privHex) => { const s = secp256k1.sign(digest, bytes(privHex), { prehash: false, lowS: true, format: "recovered" }); return hex(cat(s.slice(1), Uint8Array.of(27 + s[0]))) }
// §5.1 — a verifier reads that one form only: 0x and 130 lowercase hex digits, s ≤ n/2, v 27 or 28.
const recover = (digest, sigHex) => { try { if (!/^0x[0-9a-f]{128}1[bc]$/.test(sigHex)) throw new Error("not the one form"); const s = secp256k1.Signature.fromBytes(bytes(sigHex).slice(0, 64), "compact"); if (s.hasHighS()) throw new Error("s above n/2"); return addressOf(s.addRecoveryBit(sigHex.endsWith("c") ? 1 : 0).recoverPublicKey(digest).toBytes(false)) } catch (e) { return `unrecoverable: ${e.message}` } }
const signedForm = (obj) => eip191(utf8(canonical(obj)))

// §4.2 / §5.1 — the signed payload is the operation without signature, originEthAddress and base, with originUser inside.
// Both addresses are compared as text, never parsed: the signer writes the EIP-55 address its signature recovers.
const signedPayload = ({ signature, originEthAddress, base, ...rest }) => rest
const verifyOp = (op) => {
  if (!op?.signature || !op?.originEthAddress || !op?.originUser) return { ok: false, reason: "missing-fields" }
  if (op.originUser !== op.originEthAddress) return { ok: false, reason: "address-mismatch" }
  if (recover(signedForm(signedPayload(op)), op.signature) !== op.originEthAddress) return { ok: false, reason: "invalid-signature" }
  const { originUser, ...payload } = signedPayload(op)
  return { ok: true, normalizedOriginEthAddress: op.originEthAddress, payload: op.base === undefined ? payload : { ...payload, base: op.base } }
}
const CONTAINERS = new Set(["sync", "deltaSync", "fullStateSync"]) // §5.2

// §6.5 — a signed value verifies to `from` iff kind == "app", |now − at| ≤ maxAge and the envelope without `signature` recovers to `from`.
const verifyEnvelope = ({ signature, ...env }, now, maxAge) => env.kind === "app" && Math.abs(now - env.at) <= maxAge && !!signature && recover(signedForm(env), signature) === env.from ? env.from : null

// §6.1 — the hybrid logical clock.
const HLC = (wall) => { let physical = wall(), logical = 0; return {
  now: () => { physical = Math.max(physical, wall()); logical += 1; return { physical, logical } },
  update: (r) => { if (!r || typeof r.physical !== "number" || typeof r.logical !== "number") return; physical = Math.max(physical, r.physical); logical = Math.max(logical, r.logical) + 1 },
} }
const compare = (a, b) => !a && !b ? 0 : !a ? -1 : !b ? 1 : a.physical !== b.physical ? (a.physical < b.physical ? -1 : 1) : a.logical === b.logical ? 0 : a.logical < b.logical ? -1 : 1

// §7.2 / §7.3 / §7.5 — HKDF-SHA-256 (empty salt) → AES-256-GCM; content = DEFLATE(MessagePack(value)).
const hkdfKey = async (ikm, info, extractable = false) => subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(), info }, await subtle.importKey("raw", ikm, "HKDF", false, ["deriveKey"]), { name: "AES-GCM", length: 256 }, extractable, ["decrypt"])
const gcmOpen = async (key, ivHex, ctHex) => new Uint8Array(await subtle.decrypt({ name: "AES-GCM", iv: bytes(ivHex) }, key, bytes(ctHex)))
/** MessagePack, read from its specification — the forms a sealed value is made of, and nothing of the engine's. */
const unpack = (data) => {
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength)
  let at = 0
  const sized = (width) => (width === 1 ? view.getUint8(at++) : width === 2 ? view.getUint16((at += 2) - 2) : view.getUint32((at += 4) - 4))
  const text = (size) => new TextDecoder("utf-8", { fatal: true }).decode(data.subarray(at, (at += size)))
  const list = (size) => Array.from({ length: size }, () => read())
  const map = (size) => { const out = {}; for (let i = 0; i < size; i++) { const key = read(); out[key] = read() } return out }
  const read = () => {
    const head = data[at++]
    if (head < 0x80) return head // positive fixint
    if (head < 0x90) return map(head & 0x0f)
    if (head < 0xa0) return list(head & 0x0f)
    if (head < 0xc0) return text(head & 0x1f)
    if (head >= 0xe0) return head - 0x100 // negative fixint
    switch (head) {
      case 0xc0: return null
      case 0xc2: return false
      case 0xc3: return true
      case 0xc4: case 0xc5: case 0xc6: { const size = sized(1 << (head - 0xc4)); return data.slice(at, (at += size)) }
      case 0xca: return view.getFloat32((at += 4) - 4)
      case 0xcb: return view.getFloat64((at += 8) - 8)
      case 0xcc: case 0xcd: case 0xce: return sized(1 << (head - 0xcc))
      case 0xcf: return Number(view.getBigUint64((at += 8) - 8))
      case 0xd0: return view.getInt8(at++)
      case 0xd1: return view.getInt16((at += 2) - 2)
      case 0xd2: return view.getInt32((at += 4) - 4)
      case 0xd3: return Number(view.getBigInt64((at += 8) - 8))
      case 0xd9: case 0xda: case 0xdb: return text(sized(1 << (head - 0xd9)))
      case 0xdc: case 0xdd: return list(sized(2 << (head - 0xdc)))
      case 0xde: case 0xdf: return map(sized(2 << (head - 0xde)))
      default: throw new Error(`MessagePack: 0x${head.toString(16)} is not a form a sealed value takes`)
    }
  }
  const value = read()
  if (at !== data.length) throw new Error("MessagePack: bytes after the value")
  return value
}
const openSealed = async (key, ivHex, ctHex) => unpack(inflateSync(await gcmOpen(key, ivHex, ctHex)))
const unwrap = async (privHex, env, myPubHex) => { // §7.3: ikm = x-coordinate of ECDH; info = purpose ‖ p ‖ my compressed key, raw bytes
  if (env.v !== 2) throw new Error("sealed before 0.36.0 — re-save the record.")
  const shared = secp256k1.getSharedSecret(bytes(privHex), bytes(env.p), true).slice(1, 33)
  return hex(await gcmOpen(await hkdfKey(shared, cat(utf8("genosdb/envelope/v2"), bytes(env.p), bytes(myPubHex))), env.i, env.c))
}
// §3.3 / §7.6 — the ML-KEM-768 key, its proof, and the hybrid envelope.
const sha256 = (u8) => new Uint8Array(createHash("sha256").update(u8).digest())
const hkdfBits = async (ikm, info, bits) => new Uint8Array(await subtle.deriveBits({ name: "HKDF", hash: "SHA-256", salt: new Uint8Array(), info }, await subtle.importKey("raw", ikm, "HKDF", false, ["deriveBits"]), bits))
// §3.3: the BIP-39 seed of the phrase, the post-quantum root, and the ML-KEM keypair of a root.
const bip39Seed = async (phrase) => new Uint8Array(await subtle.deriveBits({ name: "PBKDF2", hash: "SHA-512", salt: utf8("mnemonic"), iterations: 2048 }, await subtle.importKey("raw", utf8(phrase.normalize("NFKD")), "PBKDF2", false, ["deriveBits"]), 512))
const pqRootOf = (seed) => hkdfBits(seed, utf8("genosdb/pq-root/v1"), 256)
const kemKeys = async (root) => ml_kem768.keygen(await hkdfBits(root, utf8("genosdb/kem/v1"), 512))
const kemStatement = (kem) => cat(utf8("genosdb/kem/v1"), sha256(kem)) // 14 + 32 bytes, signed as EIP-191 (§4.3)
// A kem is used only if its owner signed it and it passes FIPS 203's modulus check (§7.2), which encapsulate enforces.
const kemTrusted = ({ kem, kemSig }, address) => { try { const k = bytes(kem); return k.length === 1184 && recover(eip191(kemStatement(k)), kemSig) === address && !!ml_kem768.encapsulate(k) } catch { return false } }
const v3Kek = async (x, ss, p, r, k, usage) => subtle.importKey("raw", await hkdfBits(cat(x, ss), cat(utf8("genosdb/envelope/v3"), bytes(p), bytes(r), sha256(k)), 256), "AES-GCM", false, [usage])
const unwrapV3 = async (privHex, dk, env, myPubHex) => {
  if (env.v !== 3) throw new Error("not a v3 envelope")
  const k = bytes(env.k); if (k.length !== 1088) throw new Error("malformed ML-KEM ciphertext")
  const x = secp256k1.getSharedSecret(bytes(privHex), bytes(env.p), true).slice(1, 33)
  return hex(await gcmOpen(await v3Kek(x, ml_kem768.decapsulate(k, dk), env.p, myPubHex, k, "decrypt"), env.i, env.c))
}
const selfKey = (privHex) => hkdfKey(bytes(privHex), utf8("genosdb/self-encrypt/v3"), true) // §7.5, format v3
const selfDecrypt = async (key, text, type = "aes-gcm-self-ssm-v3") => { const f = JSON.parse(text); if (f.type !== type) throw new Error("unsupported type"); if (!f.iv || !f.encrypted) throw new Error("missing fields"); return openSealed(key, f.iv, f.encrypted) }

// ── sm.json: identity, canonical forms, signatures, verification ──
const sm = load("sm.json")
const pk0 = sm.identity.find((c) => c.name === "privkey-address")
check("sm.json · privkey-address (§3.2)", addressOf(secp256k1.getPublicKey(bytes(pk0.input.key), false)) === pk0.expected)
console.log("· sm.json · mnemonic-address (§3.1): phrase → key is BIP-39/32; proven through the bundle by verify.html, not here")
for (const c of sm.canonicalize) check(`sm.json · canonicalize · ${c.name} (§4.1)`, canonical(c.input) === c.expected, canonical(c.input))
for (const c of sm.sign) {
  const payload = { ...c.input, originUser: c.signer }
  const signature = sign(signedForm(payload), pk0.input.key)
  check(`sm.json · sign · ${c.name} re-signed byte-exact (§4.3)`, signature === c.expected.signature, signature)
  check(`sm.json · sign · ${c.name} recovers to the signer (§4.3)`, recover(signedForm(payload), c.expected.signature) === c.signer)
  check(`sm.json · sign · ${c.name} wire form (§4.4)`, eq({ ...payload, originEthAddress: c.signer, signature }, c.expected))
}
for (const c of sm.verify) check(`sm.json · verify · ${c.name} (§5.1)`, eq(verifyOp(c.input), c.expected), canonical(verifyOp(c.input)))

// ── sm-protocol.json: outgoing batches and the signed value ──
const sp = load("sm-protocol.json")
for (const c of sp.sign) c.expected.forEach((op, i) => {
  const input = c.input[i]
  if (CONTAINERS.has(op.type) || input.signature) check(`sm-protocol.json · sign · ${c.name}[${i}] passes through untouched (§5.2)`, eq(op, input) && (CONTAINERS.has(op.type) ? !op.signature : recover(signedForm(signedPayload(op)), op.signature) === op.originEthAddress))
  else check(`sm-protocol.json · sign · ${c.name}[${i}] signed by ${c.key} byte-exact (§4.3)`, op.originUser === sp.addresses[c.key] && op.originEthAddress === op.originUser && sign(signedForm(signedPayload(op)), sp.keys[c.key]) === op.signature && eq({ ...input, originUser: op.originUser, originEthAddress: op.originUser, signature: op.signature }, op))
})
const sv = sp.signed_value, env = { kind: "app", from: sp.addresses.A, at: sv.at_ms, value: sv.value }
check("sm-protocol.json · signed value re-signed byte-exact (§6.5)", eq({ ...env, signature: sign(signedForm(env), sp.keys.A) }, sv.envelope))
for (const c of sv.verify) check(`sm-protocol.json · signed value · ${c.name} (§6.5)`, verifyEnvelope(c.envelope, c.now_ms, c.max_age_ms) === c.expected, String(verifyEnvelope(c.envelope, c.now_ms, c.max_age_ms)))

// ── hlc.json: the clock ──
const hlc = load("hlc.json")
for (const c of hlc.compare) check(`hlc.json · compare · ${c.name} (§6.1)`, compare(c.input.a, c.input.b) === c.expected)
for (const c of hlc.now) { const seq = [...c.input.wall_sequence]; let last; const clock = HLC(() => (last = seq.length ? seq.shift() : last)); check(`hlc.json · now · ${c.name} (§6.1)`, eq(Array.from({ length: c.input.calls }, () => clock.now()), c.expected)) }
for (const c of hlc.update) { const clock = HLC(() => c.input.wall_now_ms); const out = []; for (const [op, ts] of c.input.ops) op === "now" ? out.push(clock.now()) : clock.update(ts); check(`hlc.json · update · ${c.name} (§6.1)`, eq(out, c.expected), canonical(out)) }

// ── envelope-encryption.json: key envelopes and the sealed record ──
const ee = load("envelope-encryption.json")
check("envelope-encryption.json · owner public key (§3.3)", hex(secp256k1.getPublicKey(bytes(ee.ownerPriv), true)) === ee.ownerPub)
check("envelope-encryption.json · reader public key (§3.3)", hex(secp256k1.getPublicKey(bytes(ee.readerPriv), true)) === ee.readerPub)
check("envelope-encryption.json · addresses (§3.2)", addressOf(bytes(ee.ownerPub)) === ee.ownerAddress && addressOf(bytes(ee.readerPub)) === ee.readerAddress)
check("envelope-encryption.json · the reader's key rides in r (§7.3)", ee.envelopeForReader.r === ee.readerPub && ee.envelopeForOwner.r === ee.ownerPub)
check("envelope-encryption.json · ECDH point owner × reader (§7.3)", hex(secp256k1.getSharedSecret(bytes(ee.ownerPriv), bytes(ee.readerPub), false)) === ee.dhSharedPointExample_owner_x_reader)
check("envelope-encryption.json · owner unwraps the CEK (§7.3)", await attempt(() => unwrap(ee.ownerPriv, ee.envelopeForOwner, ee.ownerPub)) === ee.cek)
check("envelope-encryption.json · reader unwraps the CEK (§7.3)", await attempt(() => unwrap(ee.readerPriv, ee.envelopeForReader, ee.readerPub)) === ee.cek)
const cekKey = await subtle.importKey("raw", bytes(ee.cek), "AES-GCM", false, ["decrypt"])
check("envelope-encryption.json · the sealed record opens to the plaintext (§7.2)", eq(await attempt(() => openSealed(cekKey, ee.sealed.iv, ee.sealed.encrypted)), ee.plaintext))
check("envelope-encryption.json · an envelope without v is refused with its reason (§7.3)", await unwrap(ee.readerPriv, { ...ee.envelopeForReader, v: undefined }, ee.readerPub).then(() => false, (e) => e.message === ee.refused.anEnvelopeWithoutVersion))

// ── pq-envelope.json: the post-quantum root, the ML-KEM key, the hybrid envelope, self-only v4 ──
const pq = load("pq-envelope.json")
const roots = {}
for (const [who, phrase, priv] of [["owner", pq.ownerMnemonic, pq.ownerPriv], ["reader", pq.readerMnemonic, pq.readerPriv]]) {
  const c = pq.kem[who], seed = await bip39Seed(phrase), root = (roots[who] = await pqRootOf(seed)), { publicKey } = await kemKeys(root)
  check(`pq-envelope.json · ${who} seed is the phrase's BIP-39 seed (§3.1)`, hex(seed) === c.seed)
  check(`pq-envelope.json · ${who} pqRoot derived from the seed (§3.3)`, hex(root) === c.pqRoot)
  check(`pq-envelope.json · ${who} kem derived from the root (§3.3)`, hex(publicKey) === c.kem && hex(sha256(publicKey)) === c.kemSha256)
  check(`pq-envelope.json · ${who} kemSig re-signed byte-exact (§3.3)`, sign(eip191(kemStatement(publicKey)), priv) === c.kemSig)
  check(`pq-envelope.json · ${who} kemSig recovers to the address (§3.3)`, kemTrusted(c, c.address))
}
const env3 = pq.envelopeV3ForReader, readerPub = hex(secp256k1.getPublicKey(bytes(pq.readerPriv), true)), readerDk = (await kemKeys(roots.reader)).secretKey
{
  const rnd = pq.randomness
  const { cipherText, sharedSecret } = ml_kem768.encapsulate(bytes(pq.kem.reader.kem), bytes(rnd.encapsulationMessage))
  const p = hex(secp256k1.getPublicKey(bytes(rnd.ephemeralPriv), true))
  const x = secp256k1.getSharedSecret(bytes(rnd.ephemeralPriv), bytes(readerPub), true).slice(1, 33)
  const kek = await v3Kek(x, sharedSecret, p, readerPub, cipherText, "encrypt")
  const c = hex(new Uint8Array(await subtle.encrypt({ name: "AES-GCM", iv: bytes(rnd.iv) }, kek, bytes(pq.cek))))
  check("pq-envelope.json · v3 envelope re-derived byte-exact (§7.6)", eq(env3, { v: 3, p, k: hex(cipherText), i: rnd.iv, c, r: readerPub }), canonical(env3))
  check("pq-envelope.json · reader unwraps the v3 envelope with its root's key (§7.6)", await attempt(() => unwrapV3(pq.readerPriv, readerDk, env3, readerPub)) === pq.cek)
  check("pq-envelope.json · a v3 envelope does not open as v2 (§7.6)", await throws(() => unwrap(pq.readerPriv, env3, readerPub)))
  const readerAddr = pq.kem.reader.address
  for (const [name, c] of Object.entries(pq.refused).filter(([k]) => k !== "note"))
    check(`pq-envelope.json · refuse · ${name}: kem not trusted, v2 sealed instead (§3.3, §7.6)`, !kemTrusted(c.input, readerAddr) && (recover(eip191(kemStatement(bytes(c.input.kem))), c.input.kemSig) === readerAddr) === (name === "badModulusSignedByReader") && eq(c.envelope, { v: 2, p, i: rnd.iv, c: c.envelope.c, r: readerPub }) && await attempt(() => unwrap(pq.readerPriv, c.envelope, readerPub)) === pq.cek)
}
// §7.6: the owner's own envelope (v4) — no public key, a key of the root.
const env4 = pq.envelopeV4ForOwner, ownerPub = hex(secp256k1.getPublicKey(bytes(pq.ownerPriv), true))
const v4Kek = async (ikm, usage) => subtle.importKey("raw", await hkdfBits(ikm, cat(utf8("genosdb/envelope/v4"), bytes(ownerPub)), 256), "AES-GCM", false, [usage])
check("pq-envelope.json · v4 envelope re-derived byte-exact (§7.6)", eq(env4, { v: 4, i: pq.randomness.iv, c: hex(new Uint8Array(await subtle.encrypt({ name: "AES-GCM", iv: bytes(pq.randomness.iv) }, await v4Kek(roots.owner, "encrypt"), bytes(pq.cek)))), r: ownerPub }), canonical(env4))
check("pq-envelope.json · the owner unwraps its v4 envelope with its root (§7.6)", await attempt(async () => hex(await gcmOpen(await v4Kek(roots.owner, "decrypt"), env4.i, env4.c))) === pq.cek)

const sv4 = pq.selfV4, selfKeyV4 = await hkdfKey(roots.owner, utf8("genosdb/self-encrypt/v4"), true)
check("pq-envelope.json · selfV4 · the derived key is byte-exact (§7.5)", hex(new Uint8Array(await subtle.exportKey("raw", selfKeyV4))) === sv4.derivedKey && sv4.info === "genosdb/self-encrypt/v4" && sv4.salt === "" && sv4.address === pq.kem.owner.address)
for (const c of sv4.decryptable) check(`pq-envelope.json · selfV4 · decrypt · ${c.label} (§7.5)`, c.type === "aes-gcm-self-ssm-v4" && eq(await attempt(() => selfDecrypt(selfKeyV4, c.encrypted_string, c.type)), c.plaintext))
for (const c of sv4.rejects) check(`pq-envelope.json · selfV4 · refuse · ${c.label} (§7.5)`, c.rejected === true && (await throws(() => selfDecrypt(selfKeyV4, c.input, "aes-gcm-self-ssm-v4"))))

// ── Harvest now, decrypt later (§7.6): a quantum adversary turns any public key — r in every envelope,
// pub, a signature — into its private key. The oracle is simulated with the vectors' keys, checked to be
// those public keys' discrete logs; whatever is derived from the private key alone, nothing opens, while
// the root, which the phrase alone yields, opens both (the control).
{
  const shor = pq.readerPriv, owner = pq.ownerPriv, field = sv4.decryptable[0]
  check("shor · the oracle's key is the discrete log of the envelope's r (§7.6)", hex(secp256k1.getPublicKey(bytes(shor), true)) === env3.r)
  const fromKey = [await kemKeys(bytes(shor)), await kemKeys(await pqRootOf(bytes(shor)))]
  check("shor · no ML-KEM key derived from the private key is the published one (§3.3)", fromKey.every((k) => hex(k.publicKey) !== pq.kem.reader.kem))
  for (const [i, k] of fromKey.entries()) check(`shor · the v3 envelope does not open from the private key alone (${["kem from the key", "root from the key"][i]}) (§7.6)`, await throws(() => unwrapV3(shor, k.secretKey, env3, env3.r)))
  check("shor · control: the reader's root opens it (§7.6)", await attempt(() => unwrapV3(shor, readerDk, env3, env3.r)) === pq.cek)
  for (const [label, ikm] of [["the key as the root", bytes(owner)], ["root from the key", await pqRootOf(bytes(owner))]])
    check(`shor · the v4 envelope does not open from the private key alone (${label}) (§7.6)`, await throws(async () => gcmOpen(await v4Kek(ikm, "decrypt"), env4.i, env4.c)))
  check("shor · the oracle's key is the discrete log of the author's address (§7.5)", addressOf(secp256k1.getPublicKey(bytes(owner), false)) === sv4.address)
  for (const [label, info, ikm] of [["v4 info on the key", "genosdb/self-encrypt/v4", bytes(owner)], ["v3 info on the key", "genosdb/self-encrypt/v3", bytes(owner)], ["root from the key", "genosdb/self-encrypt/v4", await pqRootOf(bytes(owner))]])
    check(`shor · the v4 field does not open from the private key alone (${label}) (§7.5)`, await throws(async () => selfDecrypt(await hkdfKey(ikm, utf8(info)), field.encrypted_string, field.type)))
  check("shor · control: the author's root opens it (§7.5)", eq(await attempt(() => selfDecrypt(selfKeyV4, field.encrypted_string, field.type)), field.plaintext))
}

// ── sm-payload.json: self-only fields ──
const pl = load("sm-payload.json")
check("sm-payload.json · identity address (§3.2)", addressOf(secp256k1.getPublicKey(bytes(pl.identity.private_key), false)) === pl.identity.address)
const key = await selfKey(pl.identity.private_key)
check("sm-payload.json · the derived key is byte-exact (§7.5)", hex(new Uint8Array(await subtle.exportKey("raw", key))).slice(2) === pl.derivation.derived_key_hex && pl.derivation.info === "genosdb/self-encrypt/v3" && pl.derivation.salt === "")
for (const c of pl.decryptable) check(`sm-payload.json · decrypt · ${c.label} (§7.5)`, c.type === "aes-gcm-self-ssm-v3" && eq(await attempt(() => selfDecrypt(key, c.encrypted_string)), c.plaintext))
for (const c of pl.rejects) check(`sm-payload.json · refuse · ${c.label} (§7.5)`, c.rejected === true && (await throws(() => selfDecrypt(key, c.input))))

// ── meta.json: the bundle the vectors describe ──
const meta = load("meta.json")
for (const [file, sha] of Object.entries(meta.bundle)) {
  const path = resolve(DIST, file.replace(/^dist\//, ""))
  if (existsSync(path)) check(`meta.json · ${file} sha256 matches ${path} (§13)`, createHash("sha256").update(readFileSync(path)).digest("hex") === sha)
  else console.log(`· meta.json · ${file}: not found at ${path} — pass --dist <dir> to bind a downloaded bundle`)
}
console.log(`· vectors extracted from genosdb ${meta.references.genosdb.sha.slice(0, 7)} / genossrv ${meta.references.genossrv.sha.slice(0, 7)} at ${meta.generated_at}`)
console.log(`\n${passed + failed} checks, ${failed} failed`)
process.exit(failed ? 1 : 0)
