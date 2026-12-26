/**
 * Built-in player for a finished video, in a PanelUI Dialog. The <video> exists only while the
 * dialog is open, so closing it releases the decoder and buffers (PERFORMANCE.md: keep nothing
 * you are not using). Files load through the Tauri asset protocol, scoped to the videos folder.
 */
import { useState } from "react";
import { DownloadIcon, FolderIcon } from "lucide-react";
import { Button } from "@/components/panelui/button";
import { Dialog } from "@/components/panelui/dialog";
import { ErrorText } from "@/components/ScreenHeader";
import { fileUrl, revealJob, SHOW_IN_FILES, type JobSummary } from "@/lib/ipc";
import { saveVideoCopy } from "@/lib/saveCopy";
import { jobDate } from "@/lib/jobs";

interface Props {
  job: JobSummary | null;
  onClose: () => void;
}

export function Player({ job, onClose }: Props) {
  const [error, setError] = useState<string | null>(null);
  const close = () => {
    setError(null);
    onClose();
  };
  return (
    <Dialog open={job !== null} onOpenChange={(open) => !open && close()}>
      <Dialog.Content size="md" showClose>
        <Dialog.Header title={job?.title || job?.id || ""} description={job ? `Finished · ${jobDate(job.id)}` : ""} />
        <Dialog.Body>
          {job?.video && <VideoView job={job} onError={setError} />}
          {error && <ErrorText>{error}</ErrorText>}
        </Dialog.Body>
        <Dialog.Footer>
          <Button
            variant="secondary"
            onClick={() => job && revealJob(job.path).catch((e) => setError(String(e)))}
          >
            <FolderIcon />
            {SHOW_IN_FILES}
          </Button>
          <Button
            variant="secondary"
            onClick={() => job && void saveVideoCopy(job.path, job.title || job.id)}
          >
            <DownloadIcon />
            Save a copy…
          </Button>
          <Dialog.Close render={<Button />}>Done</Dialog.Close>
        </Dialog.Footer>
      </Dialog.Content>
    </Dialog>
  );
}

/** The video itself; also used inline on the stage for a finished job. */
export function VideoView({ job, onError }: { job: JobSummary; onError: (message: string) => void }) {
  if (!job.video) return null;
  return (
    <video
      key={job.video}
      src={fileUrl(job.video)}
      poster={job.thumbnail ? fileUrl(job.thumbnail) : undefined}
      controls
      preload="metadata"
      className="mx-auto max-h-[60vh] rounded-xl bg-black"
      onError={() => onError(`This video could not be played. Try ${SHOW_IN_FILES} to open it.`)}
    />
  );
}
