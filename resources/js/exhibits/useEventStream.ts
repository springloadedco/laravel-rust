import { useEffect, useRef } from 'react'

/** Hold an event stream open and call the handler named for each event with its parsed data. */
export function useEventStream<Events extends Record<string, unknown>>(
    url: string,
    handlers: { [Name in keyof Events]: (data: Events[Name]) => void },
) {
    const latest = useRef(handlers)
    latest.current = handlers

    useEffect(() => {
        const stream = new EventSource(url)

        for (const name of Object.keys(latest.current)) {
            stream.addEventListener(name, (event) => latest.current[name](JSON.parse((event as MessageEvent).data)))
        }

        return () => stream.close()
    }, [url])
}
