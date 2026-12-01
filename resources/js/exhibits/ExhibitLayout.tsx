import { ReactNode } from 'react'

import css from '../../css/exhibits.css?inline'
import { Credit } from '../game/components/Credit'
import { SPRINGLOADED } from '../game/links'

type Props = { children: ReactNode; isGallery?: boolean }

/** The page every scrolling exhibit shares: a way back to the gallery, and who built it. */
export function ExhibitLayout({ children, isGallery = false }: Props) {
    return (
        <div className="exhibit">
            <style>{css}</style>

            <nav className="exhibit-nav">
                {isGallery ? <span>Laravel for Rust</span> : <a href="/">← All exhibits</a>}
                <a href={SPRINGLOADED}>Springloaded</a>
            </nav>

            <main>{children}</main>

            <footer className="exhibit-footer">
                <a className="hire" href={SPRINGLOADED}>
                    <strong>Want something built on Laravel?</strong>
                    <span>Springloaded builds in PHP and now Rust. springloaded.co →</span>
                </a>
                <Credit />
            </footer>
        </div>
    )
}
