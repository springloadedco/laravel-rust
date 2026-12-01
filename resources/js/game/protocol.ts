// What the game server sends, as src/game/mod.rs writes it.

export type Rules = {
    ticksPerSecond: number
    radius: number
    artisanSpeed: number
    crabSpeed: number
    acceleration: number
    dashBoost: number
    dashSeconds: number
    artisanDashCooldown: number
    crabDashCooldown: number
    /** How far apart a crab's and an artisan's centers are, across and up and down, when they touch. */
    pinchReach: [x: number, y: number]
    roundSeconds: number
}

export type Arena = { width: number; height: number; pillars: [x: number, y: number, r: number][] }

/** Times are on the server's clock, in milliseconds. */
export type Round = { running: boolean; hatches: number; until: number }

export type Stats = {
    people: number
    bots: number
    watching: number
    crabs: number
    artisans: number
    leaders: [name: string, points: number][]
    tickMicros: number
    slowestTickMicros: number
    messagesPerSecond: number
    bytesPerSecond: number
    memory: number
}

export type Result = {
    seconds: number
    survivors: string[]
    survivorCount: number
    pinchers: [name: string, pinches: number][]
}

export type Gain = { gained: number; points: number; pinches: number; survived: boolean }

export type ServerMessage =
    | { t: 'hello'; arena: Arena; round: Round; people: [id: number, name: string, isBot: boolean][]; rules: Rules }
    | { t: 'you'; id: number }
    | { t: 'full' }
    | { t: 'join'; id: number; name: string; bot: boolean }
    | { t: 'leave'; id: number }
    | { t: 'pinch'; by: number; who: number }
    | { t: 'hatch'; id: number }
    | { t: 'round'; arena: Arena; round: Round }
    | ({ t: 'end'; round: Round } & Result)
    | ({ t: 'gain' } & Gain)
    | ({ t: 'stats' } & Stats)
    | { t: 'pong'; at: number }

// A player's flags.
export const CRAB = 1
export const DASHING = 2
export const FROZEN = 4
export const SHIELDED = 8

export type Seen = { x: number; y: number; flags: number }

export type Snapshot = {
    /** The server's clock, in milliseconds. */
    time: number
    /** The player the camera follows: the viewer's own, or one the server picked to watch. */
    focus: number
    /** Seconds until the viewer's player can dash. */
    dashIn: number
    crabs: number
    artisans: number
    /** Where the nearest player of the other side is. */
    nearest: { x: number; y: number } | null
    players: Map<number, Seen>
}

const NOWHERE = 0xffff

export function decodeSnapshot(buffer: ArrayBuffer): Snapshot {
    const view = new DataView(buffer)
    const [nearX, nearY] = [view.getUint16(12, true), view.getUint16(14, true)]
    const count = view.getUint16(16, true)

    const players = new Map<number, Seen>()
    for (let i = 0, at = 18; i < count; i++, at += 7) {
        players.set(view.getUint16(at, true), {
            x: view.getUint16(at + 2, true) / 4,
            y: view.getUint16(at + 4, true) / 4,
            flags: view.getUint8(at + 6),
        })
    }

    return {
        time: view.getUint32(1, true),
        focus: view.getUint16(5, true),
        dashIn: view.getUint8(7) / 10,
        crabs: view.getUint16(8, true),
        artisans: view.getUint16(10, true),
        nearest: nearX === NOWHERE ? null : { x: nearX / 4, y: nearY / 4 },
        players,
    }
}
