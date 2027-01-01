import { Suspense, lazy } from "react"
import { useSearchParams } from "react-router-dom"
import { SegmentedControl } from "@/components/ui/segmented-control"

const PlaybackMonitorPage = lazy(() => import("@/pages/PlaybackMonitor"))
const DirectCachePanel = lazy(() => import("@/pages/playback-monitor/DirectCachePanel"))

function EmbyTabFallback() {
  return (
    <div className="animate-pulse space-y-4">
      <div className="h-24 rounded-[14px] bg-[var(--hg-settings-group)]" />
      <div className="h-56 rounded-[14px] bg-[var(--hg-settings-group)]" />
    </div>
  )
}

type EmbyTab = "cache" | "realtime"
const tabOptions: { value: EmbyTab; label: string }[] = [
  { value: "cache", label: "直链缓存" },
  { value: "realtime", label: "播放审计" },
]

export default function EmbyHub() {
  const [searchParams, setSearchParams] = useSearchParams()
  const rawTab = searchParams.get("tab")
  const tab: EmbyTab = rawTab === "realtime" || rawTab === "audit" ? "realtime" : "cache"
  const setTab = (next: EmbyTab) => {
    setSearchParams(
      prev => {
        const nextParams = new URLSearchParams(prev)
        nextParams.set("tab", next)
        return nextParams
      },
      { replace: true },
    )
  }

  return (
    <div className="space-y-5">
      <header className="space-y-3.5">
        <div className="min-w-0 max-w-full overflow-x-auto no-scrollbar">
          <SegmentedControl<EmbyTab>
            value={tab}
            onChange={setTab}
            className="w-max min-w-full sm:w-fit sm:min-w-0"
            options={tabOptions}
          />
        </div>
      </header>

      <Suspense fallback={<EmbyTabFallback />}>
        {tab === "realtime" ? (
          <PlaybackMonitorPage mode="activity" />
        ) : (
          <DirectCachePanel />
        )}
      </Suspense>
    </div>
  )
}
