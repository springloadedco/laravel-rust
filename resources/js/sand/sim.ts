// The sand world's rules: the server's own Rust code, built as WebAssembly (`npm run build:sim`).
// The exports here mirror sand/src/wasm.rs.

import wasmUrl from './sim.wasm?url'

type Exports = {
    memory: WebAssembly.Memory
    buffer(): number
    width(): number
    height(): number
    flip_ticks(): number
    ticks_per_second(): number
    ticks_per_beat(): number
    load(tick: number, length: number): number
    paint(element: number, radius: number, fromX: number, fromY: number, toX: number, toY: number): void
    step(): void
    tick(): number
    hash(): number
    gravity(): number
    ticks_to_turn(): number
    turn(): void
    render(): number
}

/** A line from one cell to another: element, radius, then x and y for each end. */
export type Stroke = [element: number, radius: number, fromX: number, fromY: number, toX: number, toY: number]

export class Sim {
    readonly width: number
    readonly height: number
    readonly flipTicks: number
    readonly ticksPerSecond: number
    readonly ticksPerBeat: number

    private constructor(private wasm: Exports) {
        this.width = wasm.width()
        this.height = wasm.height()
        this.flipTicks = wasm.flip_ticks()
        this.ticksPerSecond = wasm.ticks_per_second()
        this.ticksPerBeat = wasm.ticks_per_beat()
    }

    static async load(): Promise<Sim> {
        const bytes = await (await fetch(wasmUrl)).arrayBuffer()
        const { instance } = await WebAssembly.instantiate(bytes)

        return new Sim(instance.exports as unknown as Exports)
    }

    /** Replaces the world with one the server sent. */
    loadWorld(tick: number, cells: Uint8Array): boolean {
        new Uint8Array(this.wasm.memory.buffer, this.wasm.buffer(), cells.length).set(cells)
        return this.wasm.load(tick, cells.length) === 1
    }

    paint(stroke: Stroke) {
        this.wasm.paint(...stroke)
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

    /** Which way things fall: 1 is down the page, and -1 is up it. */
    get gravity() {
        return this.wasm.gravity()
    }

    /** How many ticks until gravity turns over by itself. */
    get ticksToTurn() {
        return this.wasm.ticks_to_turn() >>> 0
    }

    /** Turn gravity over now, as the server did on a beat when people voted for it. */
    turn() {
        this.wasm.turn()
    }

    /** The world as pixels, four bytes a cell. The module's memory can move, so don't keep them. */
    pixels() {
        return new Uint8ClampedArray(this.wasm.memory.buffer, this.wasm.render(), this.width * this.height * 4)
    }
}
