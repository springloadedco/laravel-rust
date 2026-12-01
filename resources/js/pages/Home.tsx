import { Link } from '@inertiajs/react'
import { useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { count, megabytes, milliseconds, uptime } from '../exhibits/format'
import { useEventStream } from '../exhibits/useEventStream'

type Reading = {
    here: number
    memory: number
    uptime: number
    servers: { born: number; latestLived: number | null }
    sand: { here: number; strokes: number }
    tag: { people: number | null; bots: number | null }
    league: { people: number | null; matches: number | null }
    canvas: { viewers: number; pixelsPlaced: number }
}

type Exhibit = { href: string; shows: string; title: string; text: string; now: string }

function exhibits(reading: Reading): Exhibit[] {
    const { servers, sand, tag, league, canvas } = reading

    return [
        {
            href: '/server',
            shows: 'Start-up',
            title: 'A server just for you',
            text: 'Every visit boots a whole new Laravel server. It answers one request and exits.',
            now:
                servers.latestLived === null
                    ? 'Nobody has asked for one yet'
                    : `${count(servers.born)} booted · the last lived ${milliseconds(servers.latestLived)} ms`,
        },
        {
            href: '/sand',
            shows: 'Heavy computation',
            title: 'Sand',
            text: 'One world of falling sand that everyone pours into. The server steps it, and so does your browser, with the same Rust.',
            now: `${count(sand.here)} here · ${count(sand.strokes)} strokes poured`,
        },
        {
            href: '/tag',
            shows: 'Shared live state',
            title: 'Crab Tag',
            text: 'Infection tag. One loop moves everyone 60 times a second.',
            now: tag.people === null ? 'Starts when someone opens it' : `${count(tag.people)} playing, ${count(tag.bots ?? 0)} bots`,
        },
        {
            href: '/league',
            shows: 'The same code in your browser',
            title: 'Crate League',
            text: 'Car soccer, PHP against Rust. The rules run on the server and, as WebAssembly, on your device.',
            now:
                league.people === null
                    ? 'Starts when someone opens it'
                    : `${count(league.people)} playing in ${count(league.matches ?? 0)} ${league.matches === 1 ? 'match' : 'matches'}`,
        },
        {
            href: '/canvas',
            shows: 'Requests that wait',
            title: 'Pixel canvas',
            text: 'Paint together. Every viewer is one request that stays open, so strokes arrive as they happen.',
            now: `${count(canvas.pixelsPlaced)} pixels placed · ${count(canvas.viewers)} watching`,
        },
    ]
}

export default function HomePage({ reading: first }: { reading: Reading }) {
    const [reading, setReading] = useState(first)

    useEventStream<{ reading: Reading }>('/here', { reading: setReading })

    return (
        <ExhibitLayout title="Laravel for Rust, live · Springloaded" isGallery>
            <header className="hero">
                <h1>
                    Laravel for Rust, <span className="text-highlight">live</span>
                </h1>
                <p>
                    Springloaded built these to find out what Laravel can do in Rust that it can't do in PHP.
                </p>
            </header>

            <p className="pulse surface-mist">
                <strong>{count(reading.here)}</strong> {reading.here === 1 ? 'copy of this page is' : 'copies of this page are'} open.
                Each is a request this server is still answering. Everything here runs in one process, which holds{' '}
                <strong>{megabytes(reading.memory)} MB</strong> and has been up <strong>{uptime(reading.uptime)}</strong>.
            </p>

            <ul className="cards">
                {exhibits(reading).map((exhibit) => (
                    <li key={exhibit.href}>
                        <Link className="card surface-mist" href={exhibit.href}>
                            <span className="eyebrow">{exhibit.shows}</span>
                            <h2>{exhibit.title}</h2>
                            <p>{exhibit.text}</p>
                            <span className="now">{exhibit.now}</span>
                        </Link>
                    </li>
                ))}
            </ul>
        </ExhibitLayout>
    )
}
