import { useProject } from "./useProject";
import { Workspace } from "./Workspace";

export function App() {
  const project = useProject();
  const { status, opening, problem, setProblem, pick } = project;
  return (
    <>
      {status
        // Another repository starts from a clean window.
        ? <Workspace key={status.root} project={project} status={status} />
        : <Welcome opening={opening} onPick={pick} />}
      {problem && <div className="toast" role="alert"><p>{problem}</p><button onClick={() => setProblem(null)}>Dismiss</button></div>}
    </>
  );
}

function Welcome({ opening, onPick }: { opening: boolean; onPick: () => void }) {
  return (
    <div className="welcome">
      <h1>Living Architecture</h1>
      {opening ? <p>Reading the project. The first time takes the longest.</p> : <p>Open a Git repository to see how it is built. The project is only read, never changed.</p>}
      {!opening && <button className="primary" onClick={onPick}>Open a repository</button>}
    </div>
  );
}
