import { useState } from 'react'
import { AlertStack, Nav, TitleBar } from './components/Chrome'
import { Desk } from './components/Desk'
import { HistoryView } from './components/HistoryView'
import { Listen } from './components/Listen'
import { Activity, FirstRun, Help, Overlay } from './components/Pages'
import { Setup } from './components/Setup'
import type { AppState } from './types'
import s from './ui.module.css'
import { useAppStore, type AppStore } from './useAppStore'

const SETUP_SKIPPED_KEY = 'projectStage.firstRunDone'
const LISTEN_UNLOCKED_KEY = 'projectStage.listenUnlocked'

function needsSetup(state: AppState) {
  return !state.auth.broadcaster && !state.auth.bot && !state.settings.twitch.oauthToken
}

function readFlag(key: string) {
  try {
    return window.localStorage.getItem(key) === '1'
  } catch {
    return false
  }
}

function Main({ store, state }: { store: AppStore; state: AppState }) {
  const [listenUnlocked, setListenUnlocked] = useState(
    () => readFlag(LISTEN_UNLOCKED_KEY) || state.listen.phase !== 'off',
  )
  const unlockListen = () => {
    try {
      window.localStorage.setItem(LISTEN_UNLOCKED_KEY, '1')
    } catch {
      /* ignore */
    }
    setListenUnlocked(true)
    store.setView('listen')
  }

  const [firstRun, setFirstRun] = useState(() => needsSetup(state) && !readFlag(SETUP_SKIPPED_KEY))
  const finishFirstRun = () => {
    try {
      window.localStorage.setItem(SETUP_SKIPPED_KEY, '1')
    } catch {
      /* ignore */
    }
    setFirstRun(false)
    store.setView('desk')
  }

  let page
  if (firstRun) {
    page = <FirstRun store={store} state={state} onFinish={finishFirstRun} />
  } else {
    switch (store.view) {
      case 'setup':
        page = <Setup store={store} state={state} />
        break
      case 'overlay':
        page = <Overlay store={store} state={state} />
        break
      case 'history':
        page = <HistoryView store={store} state={state} />
        break
      case 'activity':
        page = <Activity store={store} state={state} />
        break
      case 'help':
        page = <Help store={store} state={state} />
        break
      case 'listen':
        page = <Listen store={store} state={state} />
        break
      default:
        page = <Desk store={store} state={state} />
    }
  }

  return (
    <div className={s.app}>
      <TitleBar
        state={state}
        onSecret={() => {
          setFirstRun(false)
          unlockListen()
        }}
      />
      <Nav
        view={firstRun ? 'desk' : store.view}
        onView={(view) => {
          setFirstRun(false)
          store.setView(view)
        }}
        onShowPlayer={store.showPlayer}
        showListen={listenUnlocked}
        paidCount={state.paidRequests.length + state.needsAttention.length}
      />
      <main className={s.content}>
        <AlertStack store={store} state={state} />
        {page}
      </main>
      <footer className={s.footer}>
        <span className={s.footerNotice} aria-live="polite">
          {store.notice}
        </span>
        {state.botStatus.channel ? <span>#{state.botStatus.channel}</span> : null}
      </footer>
    </div>
  )
}

function App() {
  const store = useAppStore()
  if (!store.state) {
    return <div className={s.loading}>{store.notice}</div>
  }
  return <Main store={store} state={store.state} />
}

export default App
