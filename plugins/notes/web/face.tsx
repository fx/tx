import { useLive, type Watched } from "tx:web";
import { type ReactNode, type SubmitEvent, useId, useState } from "react";

const SERVER = "http://127.0.0.1:7359";
const OK = 200;
const STOPPED = "Nothing answers. Run tx notes serve on the machine that runs tx web.";
const TITLE = "Notes";
const LABEL = "New note";
const ADD = "Add";
const REFUSED = "The note was not added.";
const RETRY = "Try again";
const LOADING = "Loading";
const NONE = "No notes yet.";

interface Note {
  readonly id: number;
  readonly text: string;
}

const reason = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

const ask = async (request: FetchRequest): Promise<string> => {
  const { status, text } = await tx.fetch({ ...request, stream: false }).catch((error: unknown) => {
    throw new Error(`${STOPPED} (${reason(error)})`, { cause: error });
  });
  if (status !== OK) {
    throw new Error(`The server answered with status ${status}: ${text}`);
  }
  return text;
};

const watch = async (): Promise<Watched> => {
  const stream = await tx.fetch({ url: `${SERVER}/changes`, stream: true });
  if (stream.status !== OK) {
    stream.close();
    throw new Error(`The server answered with status ${stream.status}`);
  }
  return stream;
};

const load = async (): Promise<readonly Note[]> =>
  JSON.parse(await ask({ url: `${SERVER}/notes` }));

const Adding = ({ added }: { readonly added: () => void }): ReactNode => {
  const field = useId();
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState("");
  const submitted = async (event: SubmitEvent): Promise<void> => {
    event.preventDefault();
    if (sending) {
      return;
    }
    setSending(true);
    setProblem("");
    try {
      await ask({ url: `${SERVER}/add`, method: "POST", body: text });
      setText("");
      added();
    } catch (error) {
      setProblem(reason(error));
    }
    setSending(false);
  };
  return (
    <form onSubmit={submitted}>
      <label htmlFor={field}>{LABEL}</label>
      <input
        id={field}
        autoComplete="off"
        required={true}
        readOnly={sending}
        value={text}
        onChange={({ target }) => setText(target.value)}
      />
      <button type="submit">{ADD}</button>
      {problem !== "" && (
        <p role="alert">
          {REFUSED} {problem}
        </p>
      )}
    </form>
  );
};

const Notes = (): ReactNode => {
  const { value, error, reload } = useLive<readonly Note[]>(
    {
      load,
      watch: async () => {
        try {
          return await watch();
        } catch (failure) {
          reload();
          throw failure;
        }
      },
    },
    [],
  );
  return (
    <main className="notes">
      <h1>{TITLE}</h1>
      <Adding added={reload} />
      {error !== undefined && (
        <>
          <p role="alert">{reason(error)}</p>
          <button type="button" onClick={reload}>
            {RETRY}
          </button>
        </>
      )}
      {value === undefined && error === undefined && <p>{LOADING}</p>}
      {value?.length === 0 && <p>{NONE}</p>}
      <ul>
        {value?.map(({ id, text }) => (
          <li key={id}>{text}</li>
        ))}
      </ul>
    </main>
  );
};

export default Notes;
