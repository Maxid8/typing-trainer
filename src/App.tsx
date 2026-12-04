import { useCallback, useState } from "react";
import { TypingView } from "./components/TypingView";
import { SAMPLE_PASSAGES } from "./data/samplePassages";
import "./App.css";

function App() {
  const [index, setIndex] = useState(0);
  const passage = SAMPLE_PASSAGES[index];

  const next = useCallback(() => {
    setIndex((i) => (i + 1) % SAMPLE_PASSAGES.length);
  }, []);

  return (
    <main className="app">
      <h1 className="brand">
        typing<span>trainer</span>
      </h1>
      {/* The key remounts the view, so each passage starts from a clean state. */}
      <TypingView key={index} text={passage.text} source={passage.source} onNext={next} />
    </main>
  );
}

export default App;
