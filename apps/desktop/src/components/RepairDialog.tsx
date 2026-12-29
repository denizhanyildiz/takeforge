/**
 * Asks before a video with a damaged script is repaired (TF-00195), and says what came back. Shown
 * by the app shell, so the Library and the rail open the same question.
 */
import { useState } from "react";
import { AlertDialog } from "@/components/panelui/alert-dialog";
import { ErrorText } from "@/components/ScreenHeader";
import { t } from "@/i18n";
import { repairScenario, type JobSummary } from "@/lib/ipc";
import { toaster } from "@/lib/saveCopy";

interface Props {
  /** The damaged video, while the question is open. */
  job: JobSummary | null;
  onClose: () => void;
  onRepaired: () => void;
}

export function RepairDialog({ job, onClose, onRepaired }: Props) {
  const [error, setError] = useState<string | null>(null);
  const close = () => {
    setError(null);
    onClose();
  };
  const repair = async () => {
    if (!job) return;
    setError(null);
    try {
      const previous = await repairScenario(job.path);
      toaster.add({
        title: t("Video repaired"),
        description: previous
          ? t("The copy from before the last change is back. Check the script before you go on.")
          : t("There was no usable copy, so the script is empty again. Write it or paste it."),
        type: previous ? "success" : "warning",
      });
      onRepaired();
    } catch (e) {
      setError(String(e));
      throw e; // Keeps the dialog open.
    }
  };
  return (
    <AlertDialog open={job !== null} onOpenChange={(open) => !open && close()}>
      <AlertDialog.Content tone="warning">
        <AlertDialog.Title>Repair this video?</AlertDialog.Title>
        <AlertDialog.Description>
          Takeforge cannot read the script of “{job?.title || job?.id}”. It puts back the copy it kept before the
          last change; without one, the video starts again from its topic. The damaged file, the recording and the
          clips stay in the video's folder.
        </AlertDialog.Description>
        {error && <ErrorText>{error}</ErrorText>}
        <AlertDialog.Footer>
          <AlertDialog.Cancel />
          <AlertDialog.Action onClick={repair}>Repair video</AlertDialog.Action>
        </AlertDialog.Footer>
      </AlertDialog.Content>
    </AlertDialog>
  );
}
