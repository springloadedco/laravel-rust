// The game's rules: the server's own Rust code, built as WebAssembly (`npm run build:sim`).
// The numbers and layouts here mirror sim/src/lib.rs and sim/src/wasm.rs.

import wasmUrl from './sim.wasm?url'

type Exports = {
    memory: WebAssembly.Memory
    buffer(): number
    config(): number
    load(length: number): number
    set_input(seat: number, flags: number, a: number, b: number): void
    step(): number
    view(): number
}

/** What a driver is doing, as the three bytes the rules read: flags, then two numbers from -127 to 127. */
export type Input = { flags: number; a: number; b: number }

const TOWARD = 1
const BOOST = 2

export const IDLE: Input = { flags: TOWARD, a: 0, b: 0 }

/** Go the way of a vector no longer than 1. The car steers itself around to it. */
export function toward(x: number, y: number, isBoosting: boolean): Input {
    const scaled = (value: number) => Math.round(Math.max(-1, Math.min(1, value)) * 127)
    return { flags: TOWARD | (isBoosting ? BOOST : 0), a: scaled(x), b: scaled(y) }
}

export function isSameInput(one: Input, other: Input) {
    return one.flags === other.flags && one.a === other.a && one.b === other.b
}

export const PHASE = { kickoff: 0, play: 1, goal: 2, over: 3 }

/** What happened in a tick, as bits. `kick` and `pad` are shifted left by a seat. */
export const EVENT = { kick: 1, anyKick: 0x3f, bounce: 1 << 6, pad: 1 << 8, kickoff: 1 << 18, bump: 1 << 21 }

/** Where each number is in a view. A car is 7 numbers from `cars`: x, y, heading, vx, vy, boost, boosting. */
export const AT = { phase: 1, phaseTicks: 2, scored: 3, clock: 4, overtime: 5, score: 6, ball: 8, cars: 12, pads: 54 }
export const CAR_SIZE = 7

export type Pitch = {
    width: number
    height: number
    corner: number
    goalHalf: number
    goalDepth: number
    ballRadius: number
    carRadius: number
    carHalf: number
    ticksPerSecond: number
    seats: number
    pads: { x: number; y: number; isBig: boolean }[]
}

export class Sim {
    readonly pitch: Pitch

    private constructor(private wasm: Exports) {
        const config = this.floats(wasm.config())
        const pads = Array.from({ length: config[10] }, (_, pad) => {
            const [x, y, big] = config.subarray(14 + pad * 3)
            return { x, y, isBig: big === 1 }
        })
        const [width, height, corner, goalHalf, goalDepth, ballRadius, carRadius, carHalf, ticksPerSecond, seats] = config

        this.pitch = { width, height, corner, goalHalf, goalDepth, ballRadius, carRadius, carHalf, ticksPerSecond, seats, pads }
    }

    static async load(): Promise<Sim> {
        const bytes = await (await fetch(wasmUrl)).arrayBuffer()
        const { instance } = await WebAssembly.instantiate(bytes)

        return new Sim(instance.exports as unknown as Exports)
    }

    /** Replaces the world with one the server sent. */
    load(world: Uint8Array): boolean {
        new Uint8Array(this.wasm.memory.buffer, this.wasm.buffer(), world.length).set(world)
        return this.wasm.load(world.length) === 1
    }

    setInput(seat: number, input: Input) {
        this.wasm.set_input(seat, input.flags, input.a, input.b)
    }

    /** Advances the world a tick, and returns what happened as `EVENT` bits. */
    step(): number {
        return this.wasm.step()
    }

    /** The world as numbers to draw, laid out as `AT` says. */
    view() {
        return this.floats(this.wasm.view()).slice()
    }

    private floats(count: number) {
        return new Float32Array(this.wasm.memory.buffer, this.wasm.buffer(), count)
    }
}
