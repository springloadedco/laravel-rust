import { useEffect, useRef, useState } from 'react'

import css from '../../css/chess.css?inline'
import { ExhibitLayout } from '../exhibits/ExhibitLayout'
import { track } from '../exhibits/fathom'
import { count } from '../exhibits/format'

type Score = { pawns: number; mate: number | null }
type Depth = { depth: number; nodes: number; millis: number; score: Score; line: string[] }
type Played = {
    uci: string
    san: string
    placement: string
    legal: string[]
    status: string
    nodes: number
    millis: number
    depth: number | null
    php: { nodes: number; millis: number; depth: number | null; san: string | null }
}
type Thinking = { nodes: number; millis: number; depths: Depth[]; queued: number | null }

type Props = { placement: string; legal: string[]; thinkMillis: number; rustRate: number; phpRate: number; phpShare: number }

const GLYPHS: Record<string, string> = { k: '♚', q: '♛', r: '♜', b: '♝', n: '♞', p: '♟' }
const FILES = 'abcdefgh'

const ENDINGS: Record<string, string> = {
    checkmate: 'Checkmate',
    stalemate: 'Stalemate: a draw',
    repetition: 'Draw by repetition',
    'fifty-moves': 'Draw by the fifty-move rule',
    'insufficient-material': 'Draw: neither side can mate',
}

/** The board as 64 pieces, a8 first, from the first field of FEN. An empty square is ''. */
function squares(placement: string): string[] {
    return placement.split('/').flatMap((rank) => rank.split('').flatMap((c) => (/\d/.test(c) ? Array(Number(c)).fill('') : [c])))
}

/** The index in `squares` of a square such as e4. */
function index(name: string) {
    return (8 - Number(name[1])) * 8 + FILES.indexOf(name[0])
}

function nameOf(i: number) {
    return `${FILES[i % 8]}${8 - Math.floor(i / 8)}`
}

/** Show the player's move before the server confirms it. The server's placement replaces this. */
function moved(board: string[], uci: string): string[] {
    const next = [...board]
    const [from, to] = [index(uci.slice(0, 2)), index(uci.slice(2, 4))]
    const piece = next[from]
    // Castling moves the rook too, and en passant takes a pawn that isn't on the square it lands on...
    if (piece.toLowerCase() === 'k' && Math.abs(to - from) === 2) {
        const [rookFrom, rookTo] = to > from ? [from + 3, from + 1] : [from - 4, from - 1]
        next[rookTo] = next[rookFrom]
        next[rookFrom] = ''
    }
    if (piece.toLowerCase() === 'p' && from % 8 !== to % 8 && next[to] === '') next[to + (piece === 'P' ? 8 : -8)] = ''
    next[to] = uci.length === 5 ? (piece === 'P' ? uci[4].toUpperCase() : uci[4]) : piece
    next[from] = ''
    return next
}

function millisText(millis: number) {
    return millis < 1 ? 'under 1 ms' : `${count(millis)} ms`
}

function scoreText(score: Score) {
    if (score.mate !== null) return score.mate > 0 ? `White mates in ${score.mate}` : `Black mates in ${-score.mate}`
    return `${score.pawns > 0 ? '+' : ''}${score.pawns.toFixed(2)}`
}

export default function ChessPage({ placement: first, legal: firstLegal, thinkMillis, rustRate, phpRate, phpShare }: Props) {
    const [side, setSide] = useState<'w' | 'b'>('w')
    const [moves, setMoves] = useState<string[]>([])
    const [written, setWritten] = useState<string[]>([])
    const [board, setBoard] = useState(() => squares(first))
    const [legal, setLegal] = useState(firstLegal)
    const [status, setStatus] = useState('playing')
    const [picked, setPicked] = useState<number | null>(null)
    const [thinking, setThinking] = useState<Thinking | null>(null)
    const [played, setPlayed] = useState<Played | null>(null)
    const [lastMove, setLastMove] = useState<string | null>(null)
    /** The deepest search that finished for the server's last move, kept on screen after it moves. */
    const [lastDepth, setLastDepth] = useState<Depth | null>(null)
    const [hasFailed, setHasFailed] = useState(false)
    /** Until you start a game, the page shows the server playing itself. */
    const [isWatching, setIsWatching] = useState(true)
    const stream = useRef<EventSource | null>(null)

    useEffect(() => () => stream.current?.close(), [])

    const isOver = status in ENDINGS
    const isYourTurn = !thinking && !isOver && (moves.length % 2 === 0) === (side === 'w')

    /** Ask the server for its move after `game`, and follow its search. */
    const think = (game: string[]) => {
        stream.current?.close()
        setHasFailed(false)
        setThinking({ nodes: 0, millis: 0, depths: [], queued: null })
        const source = new EventSource(`/chess/think?moves=${encodeURIComponent(game.join(' '))}`)
        stream.current = source
        let done = false
        const on = <T,>(name: string, handle: (data: T) => void) =>
            source.addEventListener(name, (event) => handle(JSON.parse((event as MessageEvent).data)))

        on<{ placement: string; san: string | null; status: string }>('position', (position) => {
            setBoard(squares(position.placement))
            setStatus(position.status)
            if (position.san) setWritten((sans) => [...sans.slice(0, game.length - 1), position.san!])
            if (position.status in ENDINGS) {
                done = true
                source.close()
                setThinking(null)
                setLegal([])
            }
        })
        on<{ ahead: number }>('queued', ({ ahead }) => setThinking((now) => now && { ...now, queued: ahead }))
        on<{ nodes: number; millis: number }>('nodes', ({ nodes, millis }) => setThinking((now) => now && { ...now, nodes, millis, queued: null }))
        on<Depth>('depth', (depth) => {
            setLastDepth(depth)
            setThinking((now) => now && { ...now, nodes: Math.max(now.nodes, depth.nodes), millis: Math.max(now.millis, depth.millis), queued: null, depths: [...now.depths, depth] })
        })
        on<Played>('move', (move) => {
            done = true
            source.close()
            setMoves([...game, move.uci])
            setWritten((sans) => [...sans.slice(0, game.length), move.san])
            setBoard(squares(move.placement))
            setLegal(move.legal)
            setStatus(move.status)
            setLastMove(move.uci)
            setPlayed(move)
            setThinking((now) => now && { ...now, nodes: move.nodes, millis: move.millis })
            setTimeout(() => setThinking(null), 0)
        })
        source.onerror = () => {
            if (done) return
            source.close()
            setThinking(null)
            setHasFailed(true)
        }
    }

    const start = (as: 'w' | 'b') => {
        stream.current?.close()
        track('Start a chess game')
        setIsWatching(false)
        setSide(as)
        setMoves([])
        setWritten([])
        setBoard(squares(first))
        setLegal(firstLegal)
        setStatus('playing')
        setPicked(null)
        setPlayed(null)
        setLastMove(null)
        setLastDepth(null)
        setThinking(null)
        if (as === 'b') think([])
    }

    const click = (i: number) => {
        if (!isYourTurn) return
        const name = nameOf(i)
        if (picked !== null) {
            const from = nameOf(picked)
            const options = legal.filter((uci) => uci.startsWith(from + name))
            if (options.length > 0) {
                // A pawn that reaches the last rank becomes a queen...
                const uci = options.find((option) => option.endsWith('q')) ?? options[0]
                const game = [...moves, uci]
                if (moves.length === 0) track('Play a chess move')
                setMoves(game)
                setBoard((now) => moved(now, uci))
                setLastMove(uci)
                setPicked(null)
                setLegal([])
                think(game)
                return
            }
        }
        setPicked(legal.some((uci) => uci.startsWith(name)) ? i : null)
    }

    const targets = picked === null ? [] : legal.filter((uci) => uci.startsWith(nameOf(picked))).map((uci) => index(uci.slice(2, 4)))
    const order = side === 'w' ? board.map((_, i) => i) : board.map((_, i) => 63 - i)
    const highlighted = lastMove ? [index(lastMove.slice(0, 2)), index(lastMove.slice(2, 4))] : []

    // While it thinks, PHP's lane is the share of the same search PHP would have got through by now.
    const live = thinking && !thinking.queued ? thinking : null
    const latest = live ? (live.depths.at(-1) ?? null) : lastDepth
    const phpNodes = live ? Math.round(live.nodes * phpShare) : played?.php.nodes ?? 0
    const phpDepth = live ? (live.depths.filter((depth) => depth.nodes <= phpNodes).at(-1)?.depth ?? null) : played?.php.depth ?? null
    const rustNodes = live ? live.nodes : played?.nodes ?? 0
    const rustDepth = live ? (latest?.depth ?? null) : played?.depth ?? null

    return (
        <ExhibitLayout title="Chess · Laravel Rust">
            <style>{css}</style>
            <header>
                <span className="eyebrow">Raw speed</span>
                <h1>Chess</h1>
                <p className="lede">
                    Play the server. It thinks for {thinkMillis / 1000} second on every move, and you can watch it search. Next to it is the
                    same engine written in PHP, and how far it would have got in the same second.
                </p>
            </header>

            {isWatching ? (
                <Match onPlay={start} phpShare={phpShare} />
            ) : (
                <div className="chess">
                    <div className="chess-board-column">
                        <div className="chess-board" role="grid" aria-label="Chess board">
                            {order.map((i, shown) => {
                                const piece = board[i]
                                const isDark = (Math.floor(i / 8) + (i % 8)) % 2 === 1
                                const classes = [
                                    'square',
                                    isDark ? 'is-dark' : 'is-light',
                                    picked === i && 'is-picked',
                                    targets.includes(i) && (piece ? 'is-target is-take' : 'is-target'),
                                    highlighted.includes(i) && 'is-last',
                                ]
                                return (
                                    <button key={i} className={classes.filter(Boolean).join(' ')} onClick={() => click(i)} aria-label={`${nameOf(i)} ${piece || 'empty'}`}>
                                        {shown >= 56 && <span className="coordinate is-file">{FILES[i % 8]}</span>}
                                        {shown % 8 === 0 && <span className="coordinate is-rank">{8 - Math.floor(i / 8)}</span>}
                                        {piece && <span className={piece === piece.toUpperCase() ? 'piece is-white' : 'piece is-black'}>{GLYPHS[piece.toLowerCase()]}</span>}
                                    </button>
                                )
                            })}
                        </div>

                        <p className="chess-status" aria-live="polite">
                            {status === 'checkmate'
                                ? (moves.length % 2 === 0) === (side === 'w')
                                    ? 'Checkmate. The server wins.'
                                    : 'Checkmate. You win!'
                                : isOver
                                ? ENDINGS[status]
                                : hasFailed
                                  ? 'The server didn’t answer. Start a new game to try again.'
                                  : thinking?.queued
                                    ? `Waiting for ${thinking.queued} other ${thinking.queued === 1 ? 'game' : 'games'}: the server thinks about one move at a time`
                                    : thinking
                                      ? 'The server is thinking…'
                                      : status === 'check'
                                        ? 'Check. Your move.'
                                        : 'Your move.'}
                        </p>

                        <div className="actions">
                            <button className={side === 'w' ? 'primary' : 'secondary'} onClick={() => start('w')}>
                                New game as white
                            </button>
                            <button className={side === 'b' ? 'primary' : 'secondary'} onClick={() => start('b')}>
                                New game as black
                            </button>
                        </div>

                        {written.length > 0 && (
                            <ol className="chess-moves">
                                {written.map((san, i) => (
                                    <li key={i}>
                                        {i % 2 === 0 && <span className="chess-number">{i / 2 + 1}.</span>}
                                        {san}
                                    </li>
                                ))}
                            </ol>
                        )}
                    </div>

                    <section className="chess-think" aria-label="The search">
                        <span className="eyebrow">{live ? `Thinking · ${(live.millis / 1000).toFixed(1)} s` : played ? 'Its last move' : 'Same engine, same second'}</span>

                        <Lane
                            name="Rust"
                            detail={`about ${count(Math.round(rustRate / 100_000) / 10)} million positions a second`}
                            nodes={rustNodes}
                            depth={rustDepth}
                            move={live ? (latest?.line[0] ?? null) : (played?.san ?? null)}
                            share={1}
                            isRust
                        />
                        <Lane
                            name="PHP 8.4, JIT on"
                            detail={`about ${count(Math.round(phpRate / 1000))} thousand positions a second`}
                            nodes={phpNodes}
                            depth={phpDepth}
                            move={live ? (live.depths.filter((depth) => depth.nodes <= phpNodes).at(-1)?.line[0] ?? null) : (played?.php.san ?? null)}
                            share={rustNodes ? phpNodes / rustNodes : phpShare}
                        />

                        {(latest ?? played) && (
                            <dl className="chess-facts">
                                {latest && (
                                    <>
                                        <div>
                                            <dt>It expects</dt>
                                            <dd>{latest.line.join(' ')}</dd>
                                        </div>
                                        <div>
                                            <dt>Score</dt>
                                            <dd>{scoreText(latest.score)}</dd>
                                        </div>
                                    </>
                                )}
                                {!live && played && played.php.nodes > 0 && (
                                    <div>
                                        <dt>Positions</dt>
                                        <dd>
                                            {played.php.millis < thinkMillis
                                                ? `Both finish this search: Rust in ${millisText(played.millis)}, PHP in about ${millisText(played.php.millis)}`
                                                : `Rust saw ${(played.nodes / played.php.nodes).toFixed(1)}× as many as PHP would have`}
                                        </dd>
                                    </div>
                                )}
                                {!live && played && played.depth !== null && played.php.depth !== null && played.depth > played.php.depth && (
                                    <div>
                                        <dt>Looking ahead</dt>
                                        <dd>
                                            Rust saw {played.depth - played.php.depth} {played.depth - played.php.depth === 1 ? 'move' : 'moves'} further
                                            {played.php.san && played.php.san !== played.san && `, and PHP would have played ${played.php.san} instead`}
                                        </dd>
                                    </div>
                                )}
                            </dl>
                        )}

                        <p className="note">
                            The PHP lane doesn't run PHP. The engine is written twice, in Rust and in PHP, line for line, and searched to the same depth the
                            two visit exactly the same positions. PHP 8.4 with its JIT got through {count(phpRate)} a second to Rust's {count(rustRate)},
                            measured on the same machine, so PHP's lane is that share of the search you're watching, and the deepest search that fits in it.
                            Both engines are in <a href="https://github.com/springloadedco/laravel-rust/tree/main/chess">the code</a>.
                        </p>
                    </section>
                </div>
            )}
        </ExhibitLayout>
    )
}

type LaneProps = { name: string; detail: string; nodes: number; depth: number | null; move: string | null; share: number; isRust?: boolean }

function Lane({ name, detail, nodes, depth, move, share, isRust = false }: LaneProps) {
    return (
        <div className={isRust ? 'lane is-rust' : 'lane'}>
            <div className="lane-head">
                <strong>{name}</strong>
                <span>{detail}</span>
            </div>
            <div className="lane-bar">
                <span style={{ width: `${Math.max(0, Math.min(1, share)) * 100}%` }} />
            </div>
            <dl>
                <div>
                    <dt>Positions</dt>
                    <dd>{count(nodes)}</dd>
                </div>
                <div>
                    <dt>Depth</dt>
                    <dd>{depth === null ? '–' : `${depth} ${depth === 1 ? 'move' : 'moves'}`}</dd>
                </div>
                <div>
                    <dt>Would play</dt>
                    <dd>{move ?? '–'}</dd>
                </div>
            </dl>
        </div>
    )
}

type Seen = { nodes: number; millis: number; depth: number | null; score: Score | null; line: string[]; san: string | null }
type MatchState = {
    number: number
    opening: string
    rust: 'w' | 'b'
    placement: string
    sans: string[]
    last: string | null
    status: string
    turn: 'rust' | 'php' | null
    paused: boolean
    seen: { rust: Seen; php: Seen }
    result: 'rust' | 'php' | 'draw' | null
    tally: { rust: number; php: number; draws: number }
}

/** The server playing itself, Rust against PHP's share of the same second, until you start a game. */
function Match({ onPlay, phpShare }: { onPlay: (as: 'w' | 'b') => void; phpShare: number }) {
    const [state, setState] = useState<MatchState | null>(null)

    useEffect(() => {
        const source = new EventSource('/chess/match')
        source.addEventListener('match', (event) => setState(JSON.parse((event as MessageEvent).data)))
        return () => source.close()
    }, [])

    const board = squares(state?.placement ?? '8/8/8/8/8/8/8/8')
    const highlighted = state?.last ? [index(state.last.slice(0, 2)), index(state.last.slice(2, 4))] : []
    const rust = state?.seen.rust
    const php = state?.seen.php
    // Both bars measure against Rust's second, which PHP's search is that share of...
    const most = Math.max(rust?.nodes ?? 0, (php?.nodes ?? 0) / phpShare, 1)
    const name = (side: 'w' | 'b') => (state?.rust === side ? 'Rust' : 'PHP')
    const detail = (side: 'rust' | 'php', seen?: Seen) =>
        state?.turn === side ? `thinking · ${((seen?.millis ?? 0) / 1000).toFixed(1)} s` : 'its last move'

    const said = !state
        ? 'Setting up the board…'
        : state.result === 'draw'
          ? `${ENDINGS[state.status] ?? 'A draw'}. The next game starts in a moment.`
          : state.result
            ? `Checkmate. ${state.result === 'rust' ? 'Rust' : 'PHP'} wins. The next game starts in a moment.`
            : state.paused
              ? 'Paused while someone plays the server.'
              : state.turn
                ? `${state.turn === 'rust' ? 'Rust' : 'PHP'} is thinking…`
                : `${state.status === 'check' ? 'Check. ' : ''}${name(state.sans.length % 2 === 0 ? 'w' : 'b')} to move.`

    return (
        <div className="chess">
            <div className="chess-board-column">
                <p className="chess-match-players">
                    <span>{state && `Black: ${name('b')}`}</span>
                    <span>{state && `Game ${count(state.number + 1)} · ${state.opening}`}</span>
                </p>
                <div className="chess-board" role="img" aria-label="The server's own game">
                    {board.map((piece, i) => {
                        const isDark = (Math.floor(i / 8) + (i % 8)) % 2 === 1
                        const classes = ['square', isDark ? 'is-dark' : 'is-light', highlighted.includes(i) && 'is-last']
                        return (
                            <div key={i} className={classes.filter(Boolean).join(' ')}>
                                {i >= 56 && <span className="coordinate is-file">{FILES[i % 8]}</span>}
                                {i % 8 === 0 && <span className="coordinate is-rank">{8 - Math.floor(i / 8)}</span>}
                                {piece && <span className={piece === piece.toUpperCase() ? 'piece is-white' : 'piece is-black'}>{GLYPHS[piece.toLowerCase()]}</span>}
                            </div>
                        )
                    })}
                </div>
                <p className="chess-match-players">
                    <span>{state && `White: ${name('w')}`}</span>
                </p>

                <p className="chess-status" aria-live="polite">
                    {said}
                </p>

                <div className="actions">
                    <button className="primary" onClick={() => onPlay('w')}>
                        Play as white
                    </button>
                    <button className="secondary" onClick={() => onPlay('b')}>
                        Play as black
                    </button>
                </div>

                {state && state.sans.length > 0 && (
                    <ol className="chess-moves">
                        {state.sans.map((san, i) => (
                            <li key={i}>
                                {i % 2 === 0 && <span className="chess-number">{i / 2 + 1}.</span>}
                                {san}
                            </li>
                        ))}
                    </ol>
                )}
            </div>

            <section className="chess-think" aria-label="Both searches">
                <span className="eyebrow">While nobody plays · Rust against PHP</span>

                <Lane name="Rust" detail={detail('rust', rust)} nodes={rust?.nodes ?? 0} depth={rust?.depth ?? null} move={rust?.san ?? rust?.line[0] ?? null} share={(rust?.nodes ?? 0) / most} isRust />
                <Lane name="PHP 8.4, JIT on" detail={detail('php', php)} nodes={php?.nodes ?? 0} depth={php?.depth ?? null} move={php?.san ?? php?.line[0] ?? null} share={(php?.nodes ?? 0) / most} />

                {state && (
                    <dl className="chess-facts">
                        <div>
                            <dt>Score</dt>
                            <dd>
                                Rust {count(state.tally.rust)} · PHP {count(state.tally.php)} · {count(state.tally.draws)} {state.tally.draws === 1 ? 'draw' : 'draws'}
                            </dd>
                        </div>
                    </dl>
                )}

                <p className="note">
                    Both sides are the same engine with one second a move. Rust's side searches for the whole second. PHP's side stops after the share
                    of positions PHP 8.4 with its JIT gets through in a second, measured on the same machine, and its search is played back at that
                    speed. Nobody waits for this game: it stops the moment someone asks the server for a move.
                </p>
            </section>
        </div>
    )
}
