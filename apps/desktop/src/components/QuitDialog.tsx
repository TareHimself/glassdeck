import { commands } from "../bindings";
import { didntComplete, useQuit, waitingFor } from "../quit";
import { Button } from "./Button";
import { Dialog, DialogActions } from "./Dialog";
import { Spinner } from "./Loading";
import styles from "./QuitDialog.module.css";

/** Over every page while the app waits to quit. */
export function QuitDialog() {
  const quit = useQuit();
  switch (quit.state) {
    case "open":
      return null;
    case "waiting":
      return (
        <Dialog key="waiting" title={waitingFor(quit.tasks)} width={480}>
          <div className={styles.waiting}>
            <Spinner />
            <Button onClick={() => void commands.keepOpen()}>Keep open</Button>
          </div>
        </Dialog>
      );
    case "failed":
      return (
        <Dialog key="failed" title={didntComplete(quit.task)} width={480}>
          <DialogActions>
            <Button onClick={() => void commands.quitApp()}>Quit</Button>
            <Button variant="primary" autoFocus onClick={() => void commands.keepOpen()}>
              Keep open
            </Button>
          </DialogActions>
        </Dialog>
      );
  }
}
