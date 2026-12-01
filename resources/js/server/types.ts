/** What a server started for one visit measured about itself, in microseconds after it was asked for. */
export type Server = { number: number; pid: number; started: number; routed: number | null; asked: number }

/** The same server's life as the host that started it saw it, in microseconds after it was asked for. */
export type Life = {
    number: number
    pid: number
    bornAt: number
    queued: number
    spawned: number
    listening: number
    answered: number
    exited: number
    peakKilobytes: number | null
    exitCode: number | null
}
