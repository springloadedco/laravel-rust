import { Head, Link } from '@inertiajs/react'
import { CSSProperties, useEffect, useRef, useState } from 'react'

import css from '../../css/craft.css?inline'
import { KINDS } from '../craft/renderer'
import { useCraft } from '../craft/useCraft'
import { track } from '../exhibits/fathom'
import { count } from '../exhibits/format'
import { Logotype } from '../exhibits/Logotype'
import { Credit } from '../game/components/Credit'
import { SPRINGLOADED } from '../game/links'

/** What a press can do: build with a block, pour sand or water, or take away. 0 erases, by the numbers in craft/src/lib.rs. */
const TOOLS = [...KINDS.filter((kind) => kind.name !== 'Red'), { kind: 0, name: 'Erase', color: 'transparent' }]

type Props = {
    width: number
    height: number
    depth: number
    cells: number
    maxLoose: number
    ticksPerSecond: number
    rustStepMicros: number
    phpStepMicros: number
    phpNoJitStepMicros: number
}

const ms = (micros: number) => `${(micros / 1000).toFixed(micros < 10_000 ? 2 : 1)}\u00a0ms`

/** One language's step against the time a step has, as a bar. */
function Lane({ name, micros, budget, isRust = false }: { name: string; micros: number; budget: number; isRust?: boolean }) {
    const isOver = micros > budget
    return (
        <div className={isRust ? 'craft-lane is-rust' : 'craft-lane'}>
            <div className="craft-lane-label">
                <span>{name}</span>
                <strong>{isOver ? `${ms(micros)}, too slow` : ms(micros)}</strong>
            </div>
            <div className="craft-lane-bar">
                <span style={{ width: `${Math.min(100, (micros / budget) * 100)}%` }} />
            </div>
        </div>
    )
}

export default function CratecraftPage(props: Props) {
    const { width, height, depth, cells, maxLoose, ticksPerSecond, rustStepMicros, phpStepMicros, phpNoJitStepMicros } = props
    const budget = 1_000_000 / ticksPerSecond
    const phpShare = phpStepMicros / rustStepMicros
    const canvas = useRef<HTMLCanvasElement>(null)
    const about = useRef<HTMLDialogElement>(null)
    const [tool, setTool] = useState<(typeof TOOLS)[number]>(TOOLS[0])
    const { hud, hasFailed, hasBuilt } = useCraft(canvas, tool.kind)
    const live = hud?.status === 'live' ? hud : null

    useEffect(() => {
        if (hasBuilt) track('Build in Cratecraft')
    }, [hasBuilt])

    return (
        <div className="craft">
            <Head title="Cratecraft · Laravel Rust" />
            <style>{css}</style>

            <nav className="craft-nav">
                <Link href="/">← All exhibits</Link>
                <h1>Cratecraft</h1>
                <a href={SPRINGLOADED} onClick={() => track('Visit springloaded.co')}>
                    <Logotype className="logotype" />
                </a>
            </nav>

            <div className="craft-stage">
                <div className="craft-world">
                    <canvas ref={canvas} aria-label="A world of blocks that everyone here shares. Tap to build, drag to turn it." />

                    {live && (
                        <>
                            <p className="craft-chip is-here">
                                <strong>{count(live.here)}</strong> here · <strong>{count(live.edits)}</strong> edits made
                            </p>
                            <p className="craft-chip is-sync">
                                In step with the server · <strong>{count(live.checks)}</strong> {live.checks === 1 ? 'check' : 'checks'}
                            </p>
                            {live.serverStepMicros > 0 && (
                                <button className="craft-chip is-race" onClick={() => about.current?.showModal()}>
                                    A step: <strong>{ms(live.serverStepMicros)}</strong> in Rust · about{' '}
                                    <strong>{ms(live.serverStepMicros * phpShare)}</strong> in PHP
                                </button>
                            )}
                            {!hasBuilt && (
                                <p className="craft-hint">
                                    <span className="is-mouse">Click to build · drag to turn</span>
                                    <span className="is-touch">Tap to build · drag to turn</span>
                                </p>
                            )}
                        </>
                    )}

                    {hasFailed && <p className="craft-veil">This browser can't draw the world. It needs WebGL 2 and WebAssembly.</p>}
                    {!hasFailed && !live && (
                        <p className="craft-veil">{hud?.status === 'reconnecting' ? 'Getting the world again…' : 'Loading the world…'}</p>
                    )}
                </div>
            </div>

            <div className="craft-tools">
                <div className="craft-elements" role="group" aria-label="What to build with">
                    {TOOLS.map((choice) => (
                        <button
                            key={choice.kind}
                            className={choice.kind === 0 ? 'craft-element is-erase' : 'craft-element'}
                            style={{ '--swatch': choice.color } as CSSProperties}
                            aria-pressed={choice === tool}
                            onClick={() => setTool(choice)}
                        >
                            <span className="craft-name">{choice.name}</span>
                        </button>
                    ))}
                </div>

                <div className="craft-row">
                    <p className="craft-keys">
                        <span className="is-mouse">Click to build · right-click to take away · drag to turn · right-drag or WASD to move · scroll to zoom · R to reset</span>
                        <span className="is-touch">Tap to build · hold to pour · drag to turn · two fingers to move and zoom</span>
                    </p>

                    <button className="craft-about" onClick={() => about.current?.showModal()}>
                        How it works
                    </button>
                </div>
            </div>

            <dialog ref={about} className="craft-dialog surface-white" aria-labelledby="craft-about-title">
                <h2 id="craft-about-title">A million cells, stepped twice</h2>
                <p>
                    Everyone here builds in the same world, {width} by {depth} cells and {height} high: {count(cells)} in all. Sand
                    and water fall and flow through what people build. The server steps the world 30 times a second, and your
                    browser steps its own copy with the same Rust, built as WebAssembly, so only the blocks people place cross the
                    network. Once a second the two compare a hash of every cell.
                </p>
                <p>
                    A step only visits the parts of the world where something moved lately, which is why a world this big costs the
                    server a millisecond or so. Up to {count(maxLoose)} cells of sand and water fit, and the world, with a log of every
                    block and who placed it, outlasts a deploy.
                </p>
                <h3>Rust against PHP</h3>
                <p>
                    The rules are written twice, in Rust and in PHP, line for line, and the same world with the same edits comes out the
                    same in both, cell for cell. With 20 people pouring and building, on one core of the same machine, a step took:
                </p>
                <div className="craft-race">
                    <Lane name="Rust" micros={rustStepMicros} budget={budget} isRust />
                    <Lane name="PHP 8.4, JIT on" micros={phpStepMicros} budget={budget} />
                    <Lane name="PHP 8.4, JIT off" micros={phpNoJitStepMicros} budget={budget} />
                    <p className="craft-race-note">
                        Each bar is out of the {ms(budget)} a step has, {ticksPerSecond} times a second. PHP uses {Math.round((phpStepMicros / budget) * 100)}% of the
                        core for the world alone, beside the other exhibits; Rust uses {Math.round((rustStepMicros / budget) * 100)}%.
                        The PHP figure on the world is this server's own step, {phpShare.toFixed(1)} times over.
                    </p>
                </div>
                {live && live.stepMicros > 0 && (
                    <dl>
                        <div>
                            <dt>The server's slowest step this second</dt>
                            <dd>{(live.serverStepMicros / 1000).toFixed(2)} ms</dd>
                        </div>
                        <div>
                            <dt>A step on this device</dt>
                            <dd>{(live.stepMicros / 1000).toFixed(2)} ms</dd>
                        </div>
                        <div>
                            <dt>Parts of the world moving</dt>
                            <dd>
                                {count(live.awake)} of {count(live.chunks)}
                            </dd>
                        </div>
                        <div>
                            <dt>Sand and water</dt>
                            <dd>{count(live.loose)} cells</dd>
                        </div>
                        <div>
                            <dt>Times your world has matched the server's</dt>
                            <dd>{count(live.checks)}</dd>
                        </div>
                    </dl>
                )}
                <Credit />
                <form method="dialog">
                    <button className="craft-close">Back to building</button>
                </form>
            </dialog>
        </div>
    )
}
