import { Head, Link } from '@inertiajs/react'
import { ReactNode } from 'react'

import css from '../../css/exhibits.css?inline'
import { Credit } from '../game/components/Credit'
import { SPRINGLOADED } from '../game/links'
import { AppearanceToggle } from './AppearanceToggle'
import { track } from './fathom'
import { Logotype } from './Logotype'

type Props = { title: string; children: ReactNode; isGallery?: boolean }

/** The page every scrolling exhibit shares: its title in the browser, a way back to the gallery, and who built it. */
export function ExhibitLayout({ title, children, isGallery = false }: Props) {
    return (
        <div className="exhibit">
            <Head title={title} />
            <style>{css}</style>

            <nav className="exhibit-nav">
                {isGallery ? <span>Laravel for Rust</span> : <Link href="/">← All exhibits</Link>}
                <a href={SPRINGLOADED} onClick={() => track('Visit springloaded.co')}>
                    <Logotype className="logotype" />
                </a>
            </nav>

            <main>{children}</main>

            <footer className="exhibit-footer">
                <a className="hire surface-energy" href={SPRINGLOADED} onClick={() => track('Click hire banner')}>
                    <span className="hire-words">
                        <strong>Want something built on Laravel?</strong>
                        <span>Springloaded builds in PHP, and now in Rust.</span>
                    </span>
                    <span className="primary">springloaded.co →</span>
                </a>
                <div className="exhibit-colophon">
                    <Credit />
                    <AppearanceToggle />
                </div>
            </footer>
        </div>
    )
}
