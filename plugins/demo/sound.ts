const rate = 8000;
const pitch = 440;
const loudness = 8192;
const frames = 2000;
const width = 52;

let state = "press p to play a short tone";

const tone = (): Uint8Array => {
  const samples = new Int16Array(frames);
  for (let index = 0; index < frames; index += 1) {
    samples[index] = Math.round(Math.sin((2 * Math.PI * pitch * index) / rate) * loudness);
  }
  return new Uint8Array(samples.buffer);
};

const failed = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return "failed";
};

const sound = async (): Promise<void> => {
  const playback = await tx.audio.play({
    format: "pcm",
    encoding: "s16le",
    rate,
    channels: 1,
    data: tone(),
  });
  state = `playing ${pitch} Hz for a quarter of a second`;
  state = `the tone ${await playback.wait()}`;
};

const play = (): void => {
  state = "starting the tone";
  sound().catch((error: unknown): void => {
    state = failed(error);
  });
};

const wrapped = (text: string): Node[] => {
  const lines: string[] = [];
  let line = "";
  for (const word of text.split(" ")) {
    if (line !== "" && line.length + 1 + word.length > width) {
      lines.push(line);
      line = word;
    } else if (line === "") {
      line = word;
    } else {
      line = `${line} ${word}`;
    }
  }
  lines.push(line);
  return lines.map((shown): Node => ({ type: "text", text: shown, variable: "muted" }));
};

export const soundView = (): Node[] => [
  {
    type: "box",
    title: "sound",
    round: true,
    padX: 1,
    children: [
      { type: "text", text: "tx.audio plays samples on the default output device" },
      ...wrapped(state),
    ],
  },
  { type: "text", text: "p play   Tab tasks", variable: "chrome" },
];

export const soundKey = (pressed: Key): void => {
  if (pressed.key === "p") {
    play();
  }
};
