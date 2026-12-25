import { Component, type ReactNode } from 'react'
import { APP_NAME } from './branding'

type Props = {
  children: ReactNode
}

type State = {
  error: Error | null
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = {
    error: null,
  }

  static getDerivedStateFromError(error: Error) {
    return { error }
  }

  componentDidCatch(error: Error, errorInfo: { componentStack: string }) {
    console.error('ErrorBoundary caught renderer error', error, errorInfo)
  }

  render() {
    if (this.state.error) {
      return (
        <main
          style={{
            minHeight: '100vh',
            padding: 32,
            display: 'grid',
            placeItems: 'center',
            color: '#f7f6ff',
          }}
        >
          <section
            style={{
              maxWidth: 760,
              width: '100%',
              padding: 28,
              borderRadius: 22,
              border: '1px solid rgba(143, 240, 255, 0.25)',
              background: 'linear-gradient(180deg, rgba(18, 22, 40, 0.96), rgba(11, 15, 29, 0.98))',
            }}
          >
            <p style={{ marginTop: 0, marginBottom: 10, letterSpacing: '0.18em', textTransform: 'uppercase', color: '#8ff0ff' }}>
              {APP_NAME}
            </p>
            <h1 style={{ marginTop: 0 }}>A interface encontrou um erro</h1>
            <p>Ocorreu um erro inesperado ao renderizar a tela.</p>
            <pre style={{ whiteSpace: 'pre-wrap', color: 'rgba(195, 200, 242, 0.85)' }}>
              {this.state.error.stack || this.state.error.message}
            </pre>
          </section>
        </main>
      )
    }

    return this.props.children
  }
}
