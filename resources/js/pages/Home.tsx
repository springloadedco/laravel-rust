import { Link } from '@inertiajs/react'
import { useState } from 'react'

import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { track } from '../exhibits/fathom'
import { count, megabytes, milliseconds, uptime } from '../exhibits/format'
import { useEventStream } from '../exhibits/useEventStream'
import { REPOSITORY } from '../game/links'

type Reading = {
    here: number
    memory: number
    uptime: number
    servers: { born: number; latestLived: number | null }
    sand: { here: number; strokes: number }
    tag: { people: number | null; bots: number | null }
    league: { people: number | null; matches: number | null }
    canvas: { viewers: number; pixelsPlaced: number }
    chess: { moves: number; positions: number }
    cratecraft: { here: number; edits: number }
    /** Times are microseconds: how long each sleeping app took to answer in the latest counted race. */
    wake: { races: number; latest: { laps: { name: string; asleep: number | null }[] } | null }
    /** The Laravel Cloud deployment that put this process live: how long it took, and cargo's share. */
    deploy: { number: string; commit: string; seconds: number; compile: number | null } | null
    /** The App cluster's compute, from Laravel Cloud's API. Memory is in MiB. */
    compute: { size: string; cpus: number; memory: number; replicas: number; maxReplicas: number; autoscales: boolean; region: string } | null
    /** Measured in this process. perSecond and cpu cover the last minute; cpu is in CPUs, so 0.25 is a quarter of one. */
    load: { answered: number; perSecond: number; busiest: number; open: number; mostOpen: number; cpu: number }
}

/**
 * Laravel Cloud scales a Laravel Rust app on requests in flight, and counts 373 for each vCPU,
 * from its own load tests: https://cloud.laravel.com/docs/compute#event-loop-runtimes
 */
const IN_FLIGHT_PER_VCPU = 373
const COMPUTE_DOCS = 'https://cloud.laravel.com/docs/compute#event-loop-runtimes'

/** What Laravel Cloud gives this process, and what it's doing with it. */
function WhereItRuns({ reading }: { reading: Reading }) {
    const { compute, load } = reading
    const cpus = compute ? compute.cpus : 1

    return (
        <section className="runs">
            <span className="eyebrow">Where it runs</span>
            <h2>{compute ? `${compute.cpus} vCPU and ${compute.memory} MiB on Laravel Cloud` : 'One process'}</h2>

            <p className="lived">
                <strong>{count(load.open)}</strong> live {load.open === 1 ? 'connection' : 'connections'} right now
                {compute && (
                    <>
                        . Laravel Cloud rates this server for <strong>{count(IN_FLIGHT_PER_VCPU * compute.cpus)}</strong> at once
                    </>
                )}
                .
            </p>

            <div className="runs-facts">
                {compute && (
                    <dl>
                        <dt className="runs-head">From Laravel Cloud</dt>
                        <div>
                            <dt>Compute</dt>
                            <dd>
                                {compute.size} · {compute.cpus} vCPU · {compute.memory} MiB
                            </dd>
                        </div>
                        <div>
                            <dt>Replicas</dt>
                            <dd>
                                {compute.autoscales
                                    ? `${compute.replicas} to ${compute.maxReplicas}, autoscaling`
                                    : `${compute.replicas}, autoscaling off`}
                            </dd>
                        </div>
                        <div>
                            <dt>Region</dt>
                            <dd>{compute.region}</dd>
                        </div>
                    </dl>
                )}

                <dl>
                    <dt className="runs-head">Measured in this process</dt>
                    <div>
                        <dt>Requests, last minute</dt>
                        <dd>{load.perSecond.toFixed(1)} a second</dd>
                    </div>
                    <div>
                        <dt>CPU, last minute</dt>
                        <dd>
                            {Math.round((load.cpu / cpus) * 100)}% of {compute ? `its ${cpus === 1 ? 'vCPU' : `${cpus} vCPUs`}` : 'one CPU'}
                        </dd>
                    </div>
                    <div>
                        <dt>Memory</dt>
                        <dd>{compute ? `${megabytes(reading.memory)} of ${compute.memory} MiB` : `${megabytes(reading.memory)} MiB`}</dd>
                    </div>
                    <div>
                        <dt>Busiest second</dt>
                        <dd>{count(load.busiest)} requests</dd>
                    </div>
                    <div>
                        <dt>Most connections at once</dt>
                        <dd>{count(load.mostOpen)}</dd>
                    </div>
                    <div>
                        <dt>Answered in all</dt>
                        <dd>{count(load.answered)} requests</dd>
                    </div>
                </dl>
            </div>

            <p className="note">
                A live connection is a page getting updates as they happen, like this one, or a game being played, plus any request being
                answered. Laravel Cloud adds servers when an app holds more than {IN_FLIGHT_PER_VCPU} of them for each vCPU, a number{' '}
                <a href={COMPUTE_DOCS}>from its own load tests</a> of Laravel Rust. Autoscaling is off here, so this server is the only one.
                Requests and CPU are counted by this process, CPU from Linux's /proc, including the servers it starts for single visits.
            </p>
        </section>
    )
}

/** `surface` is the brand colour of the exhibit's block, which its own page keeps. */
type Exhibit = { href: string; surface: string; shows: string; title: string; text: string; now: string; go: string }

function exhibits(reading: Reading): Exhibit[] {
    const { servers, sand, tag, league, canvas, chess, cratecraft, wake } = reading
    const woke = (name: string) => wake.latest?.laps.find((lap) => lap.name === name)?.asleep ?? null
    const [rust, php] = [woke('rust'), woke('php')]

    return [
        {
            href: '/server',
            surface: 'surface-blossom',
            go: 'Boot one',
            shows: 'Start-up',
            title: 'A server just for you',
            text: 'Every visit boots a whole new Laravel server. It answers one request and exits.',
            now:
                servers.latestLived === null
                    ? 'Nobody has asked for one yet'
                    : `${count(servers.born)} booted · the last lived ${milliseconds(servers.latestLived)} ms`,
        },
        {
            href: '/wake',
            surface: 'surface-energy',
            go: 'Race',
            shows: 'Scale to zero',
            title: 'Wake race',
            text: 'Three sleeping Laravel apps on $6 boxes, one in Rust and two in PHP. Wake them all at once and see which answers first.',
            now:
                rust === null || php === null
                    ? 'Nobody has raced them yet'
                    : `Last race: Rust woke in ${count(Math.round(rust / 1000))} ms, PHP in ${count(Math.round(php / 1000))} ms`,
        },
        {
            href: '/sand',
            surface: 'surface-tech-gray',
            go: 'Pour some',
            shows: 'Heavy computation',
            title: 'Sand',
            text: 'One world of falling sand that everyone pours into. The server steps it, and so does your browser, with the same Rust.',
            now: `${count(sand.here)} here · ${count(sand.strokes)} strokes poured`,
        },
        {
            href: '/tag',
            surface: 'surface-energy',
            go: 'Play',
            shows: 'Shared live state',
            title: 'Crab Tag',
            text: 'Infection tag. One loop moves everyone 60 times a second.',
            now: tag.people === null ? 'Starts when someone opens it' : `${count(tag.people)} playing, ${count(tag.bots ?? 0)} bots`,
        },
        {
            href: '/league',
            surface: 'surface-slate-gray',
            go: 'Play',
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
            surface: 'surface-black',
            go: 'Paint',
            shows: 'Requests that wait',
            title: 'Pixel canvas',
            text: 'Paint together. Every viewer is one request that stays open, so strokes arrive as they happen.',
            now: `${count(canvas.pixelsPlaced)} pixels placed · ${count(canvas.viewers)} watching`,
        },
        {
            href: '/chess',
            surface: 'surface-mist',
            go: 'Play',
            shows: 'Raw speed',
            title: 'Chess',
            text: 'Play the server. Rust makes millions of positions a move cheap, and the page shows how far the same engine in PHP gets in that second.',
            now:
                chess.moves === 0
                    ? 'Nobody has played it yet'
                    : `${count(chess.moves)} ${chess.moves === 1 ? 'move' : 'moves'} played · ${count(chess.positions)} positions searched`,
        },
        {
            href: '/cratecraft',
            surface: 'surface-blossom',
            go: 'Build',
            shows: 'A million cells, twice',
            title: 'Cratecraft',
            text: 'Build in one world of blocks, and pour sand and water through it. The server and your browser step all million cells with the same Rust.',
            now: `${count(cratecraft.here)} here · ${count(cratecraft.edits)} edits made`,
        },
    ]
}

export default function HomePage({ reading: first }: { reading: Reading }) {
    const [reading, setReading] = useState(first)

    useEventStream<{ reading: Reading }>('/here', { reading: setReading })

    return (
        <ExhibitLayout title="Laravel Rust · Springloaded" isGallery>
            <header>
                <span className="eyebrow">Exhibits by Springloaded</span>
                <h1>
                    Laravel <span className="text-highlight">Rust</span>
                </h1>
                <p className="lede">
                    Springloaded spun up these experiments to see what Laravel Rust makes cheap. We're running on the
                    smallest possible Laravel Cloud instance, and chose exhibits we thought might typically crush a PHP
                    server CPU. Let's try to crush this one!
                </p>
            </header>

            <p className="pulse">
                <strong>{count(reading.here)}</strong> {reading.here === 1 ? 'copy of this page is' : 'copies of this page are'} open.
                Each is a request this server is still answering. Everything here runs in one process, which holds{' '}
                <strong>{megabytes(reading.memory)} MB</strong> and has been up <strong>{uptime(reading.uptime)}</strong>.
                {reading.deploy && (
                    <>
                        {' '}
                        Laravel Cloud deployed this revision,{' '}
                        <a href={`${REPOSITORY}/commit/${reading.deploy.commit}`}>{reading.deploy.commit.slice(0, 7)}</a>, in{' '}
                        <strong>{uptime(reading.deploy.seconds)}</strong>
                        {reading.deploy.compile !== null && (
                            <>
                                , and compiling its Rust took <strong>{`${reading.deploy.compile.toFixed(2)}\u00a0s`}</strong>
                            </>
                        )}
                        .
                    </>
                )}
            </p>

            <ul className="cards">
                {exhibits(reading).map((exhibit) => (
                    <li key={exhibit.href}>
                        <Link className={`card ${exhibit.surface}`} href={exhibit.href} onClick={() => track(`Open ${exhibit.title}`)}>
                            <span className="eyebrow">{exhibit.shows}</span>
                            <h2>{exhibit.title}</h2>
                            <p>{exhibit.text}</p>
                            <span className="card-foot">
                                <span className="now">{exhibit.now}</span>
                                <span className="go">{exhibit.go} →</span>
                            </span>
                        </Link>
                    </li>
                ))}
            </ul>

            <WhereItRuns reading={reading} />
        </ExhibitLayout>
    )
}
