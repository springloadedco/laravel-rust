// Cratecraft's rules: the server's own Rust code, built as WebAssembly (`npm run build:sim`).
// The exports here mirror craft/src/wasm.rs.

import wasmUrl from './sim.wasm?url'

type Exports = {
    memory: WebAssembly.Memory
    buffer(): number
    width(): number
    height(): number
    depth(): number
    chunk(): number
    ticks_per_second(): number
    ticks_per_beat(): number
    load(tick: number, length: number): number
    edit(kind: number, x: number, y: number, z: number): void
    step(): void
    tick(): number
    hash(): number
    loose(): number
    cells(): number
    dirty(): number
    drawn(): void
}

export class Sim {
    readonly ticksPerSecond: number
    readonly ticksPerBeat: number
    readonly chunk: number

    private constructor(private wasm: Exports) {
        this.ticksPerSecond = wasm.ticks_per_second()
        this.ticksPerBeat = wasm.ticks_per_beat()
        this.chunk = wasm.chunk()
    }

    static async load(): Promise<Sim> {
        const bytes = await (await fetch(wasmUrl)).arrayBuffer()
        const { instance } = await WebAssembly.instantiate(bytes)

        return new Sim(instance.exports as unknown as Exports)
    }

    get width() {
        return this.wasm.width()
    }

    get height() {
        return this.wasm.height()
    }

    get depth() {
        return this.wasm.depth()
    }

    /** Replaces the world with one the server sent. */
    loadWorld(tick: number, bytes: Uint8Array): boolean {
        new Uint8Array(this.wasm.memory.buffer, this.wasm.buffer(), bytes.length).set(bytes)
        return this.wasm.load(tick, bytes.length) === 1
    }

    edit(kind: number, x: number, y: number, z: number) {
        this.wasm.edit(kind, x, y, z)
    }

    step() {
        this.wasm.step()
    }

    get tick() {
        return this.wasm.tick() >>> 0
    }

    /** A number that differs when two worlds do. */
    hash() {
        return this.wasm.hash() >>> 0
    }

    get loose() {
        return this.wasm.loose()
    }

    /** The cells, x fastest, then z, then y from the floor up. The module's memory can move, so don't keep them. */
    cells() {
        return new Uint8Array(this.wasm.memory.buffer, this.wasm.cells(), this.width * this.height * this.depth)
    }

    /** Which chunks changed since `drawn`, one byte each, x fastest, then z, then y. */
    dirty() {
        const chunks = (this.width * this.height * this.depth) / this.chunk ** 3
        return new Uint8Array(this.wasm.memory.buffer, this.wasm.dirty(), chunks)
    }

    drawn() {
        this.wasm.drawn()
    }
}
