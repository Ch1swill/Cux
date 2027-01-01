import { Suspense, lazy, useEffect, useState } from "react"
import { BrowserRouter, Routes, Route, Navigate } from "react-router-dom"
import { appBasePath, getToken, isEmbeddedBase, probeEmbeddedSession } from "@/lib/utils"
import { ToastProvider } from "@/components/ui/toast"

const CHUNK_RELOAD_KEY = "hexgate:chunk-reload"

function isChunkLoadError(error: unknown) {
  const message = error instanceof Error ? error.message : String(error)
  return /chunk|dynamically imported module|module script/i.test(message)
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
function lazyWithReload<T extends React.ComponentType<any>>(loader: () => Promise<{ default: T }>) {
  return lazy(() =>
    loader()
      .then(mod => {
        sessionStorage.removeItem(CHUNK_RELOAD_KEY)
        return mod
      })
      .catch(error => {
        if (isChunkLoadError(error) && sessionStorage.getItem(CHUNK_RELOAD_KEY) !== "1") {
          sessionStorage.setItem(CHUNK_RELOAD_KEY, "1")
          window.location.reload()
          return new Promise<{ default: T }>(() => undefined)
        }
        throw error
      })
  )
}

const Layout = lazyWithReload(() => import("@/components/Layout"))
const LoginPage = lazyWithReload(() => import("@/pages/Login"))
const DashboardPage = lazyWithReload(() => import("@/pages/Dashboard"))
const EmbyHub = lazyWithReload(() => import("@/pages/EmbyHub"))
const UserGroups = lazyWithReload(() => import("@/pages/UserList"))
const LogsPage = lazyWithReload(() => import("@/pages/Logs"))

function ProtectedRoute({ children }: { children: React.ReactNode }) {
  const hasToken = Boolean(getToken())
  const embedded = isEmbeddedBase()
  const [status, setStatus] = useState<"checking" | "authed" | "unauthed">(() => {
    if (hasToken) return "authed"
    return embedded ? "checking" : "unauthed"
  })

  useEffect(() => {
    if (hasToken || !embedded) return
    let active = true
    void probeEmbeddedSession().then(info => {
      if (!active) return
      if (info.authenticated) {
        setStatus("authed")
      } else {
        setStatus("unauthed")
        if (info.embeddedInLux) {
          window.location.replace("/")
        }
      }
    })
    return () => {
      active = false
    }
  }, [hasToken, embedded])

  if (status === "checking") {
    return (
      <div className="mx-auto max-w-4xl p-6">
        <PageLoading />
      </div>
    )
  }
  if (status === "unauthed") {
    if (embedded) return null
    return <Navigate to="/login" replace />
  }
  return <>{children}</>
}

function PageLoading() {
  return (
    <div className="animate-pulse space-y-5">
      <div className="h-8 w-44 rounded-xl bg-muted" />
      <div className="h-4 w-72 rounded-lg bg-muted" />
      <div className="h-[280px] rounded-[18px] border border-border bg-card" />
    </div>
  )
}

export default function App() {
  const basename = appBasePath() || undefined
  return (
    <ToastProvider>
      <BrowserRouter basename={basename}>
        <Suspense fallback={<PageLoading />}>
          <Routes>
            <Route path="/login" element={<LoginPage />} />
            <Route path="/" element={<ProtectedRoute><Layout /></ProtectedRoute>}>
              <Route index element={<DashboardPage />} />
              <Route path="emby" element={<EmbyHub />} />
              <Route path="groups" element={<UserGroups />} />
              <Route path="logs" element={<LogsPage />} />
              <Route path="*" element={<Navigate to="/" replace />} />
            </Route>
          </Routes>
        </Suspense>
      </BrowserRouter>
    </ToastProvider>
  )
}
