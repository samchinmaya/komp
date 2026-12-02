import heldout from "@/data/heldout.json";
import redaction from "@/data/redaction.json";
import runner from "@/data/benchmarks-ci.json";
import verified from "@/data/verified.json";
import { fmt, links } from "@/data/site";

/*
 * Everything here is written by scripts/verify.py, which the website workflow
 * runs before each deploy: the numbers describe the commit that is live.
 */

const held = heldout.total["held-out"];
const tuning = heldout.total.tuning;
const baseline = heldout.baseline && { ...heldout.baseline, komp: `v${heldout.baseline.komp}` };
const when = new Intl.DateTimeFormat("en-GB", { dateStyle: "long", timeZone: "UTC" }).format(new Date(verified.at));
const commit = verified.commit.slice(0, 7);
const go = runner.logs[0];
const largest = runner.scale[runner.scale.length - 1];

const STATS = [
  [`${held.reduction}%`, "fewer tokens on logs komp has never seen"],
  [`${held.problemsKept} of ${held.problems}`, "error and warning events kept on those logs"],
  [`${redaction.caught} of ${redaction.planted}`, "planted secrets and personal data removed"],
  [`${redaction.harmlessKept} of ${redaction.harmless}`, "harmless values (private IPs, IDs, hashes) kept"],
];

function Tag({ split }: { split: string }) {
  const held = split === "held-out";
  return (
    <span className={`whitespace-nowrap rounded-md px-1.5 py-0.5 font-mono text-[11px] ${held ? "bg-snow text-[#081018]" : "bg-raise text-dim"}`}>
      {held ? "held out" : "tuning"}
    </span>
  );
}

export function Verified() {
  const misses = redaction.kinds.filter((kind) => kind.caught < kind.planted);
  return (
    <div className="mt-8">
      <p className="max-w-[680px] text-[17px] leading-relaxed text-soft">
        Benchmarks on our own test logs can flatter. So комп is also measured on {heldout.datasets.length} public logs from{" "}
        <a href={heldout.source} className="underline decoration-snow/30 underline-offset-4 hover:text-snow">
          Loghub
        </a>
        , from phones to supercomputers, where people wrote down every event in advance. Half of them were used to improve the parser. The other half were held out and never looked at while changing комп.
      </p>

      <dl className="mt-8 grid grid-cols-2 gap-x-6 gap-y-6 min-[901px]:grid-cols-4">
        {STATS.map(([amount, text]) => (
          <div key={text} className="flex flex-col-reverse">
            <dt className="mt-1 text-[14px] text-dim">{text}</dt>
            <dd className="font-display text-[27px] leading-[1.2] tracking-[-0.03em]">{amount}</dd>
          </div>
        ))}
      </dl>

      <div className="mt-8 overflow-x-auto rounded-2xl border border-rule bg-panel">
        <table className="w-full min-w-[620px] border-collapse text-left text-[14px]">
          <caption className="px-4 pt-4 text-left text-[15px]">Each public log, {fmt(heldout.datasets[0].lines)} lines</caption>
          <thead>
            <tr className="border-b border-rule font-mono text-[12px] text-dim">
              <th scope="col" className="px-4 py-3 font-normal">system</th>
              <th scope="col" className="px-4 py-3 font-normal">set</th>
              <th scope="col" className="px-4 py-3 font-normal">tokens</th>
              <th scope="col" className="px-4 py-3 font-normal">fewer</th>
              <th scope="col" className="px-4 py-3 text-right font-normal">errors and warnings kept</th>
            </tr>
          </thead>
          <tbody>
            {heldout.datasets.map((d) => (
              <tr key={d.key} className="border-b border-rule last:border-b-0">
                <th scope="row" className="px-4 py-2.5 font-normal">{d.label}</th>
                <td className="px-4 py-2.5">
                  <Tag split={d.split} />
                </td>
                <td className="px-4 py-2.5 font-mono text-[12.5px] text-soft">
                  ~{fmt(d.tokensBefore)} → ~{fmt(d.tokensAfter)}
                </td>
                <td className="w-[18%] px-4 py-2.5 font-mono text-[12.5px] text-ice">
                  {d.reduction}%
                  <div className="mt-1.5 h-1 overflow-hidden rounded-full bg-snow/10" aria-hidden="true">
                    <div className="h-full rounded-full bg-snow" style={{ width: `${d.reduction}%` }} />
                  </div>
                </td>
                <td className="px-4 py-2.5 text-right font-mono text-[12.5px] text-soft">{d.problems ? `${d.problemsKept} of ${d.problems}` : "none in this log"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <p className="mt-3 max-w-[760px] text-[13.5px] leading-relaxed text-dim">
        An event counts as kept when every fixed word of its Loghub template is still in the summary. On the tuning half комп kept {tuning.problemsKept} of {tuning.problems} error and warning events
        {baseline ? `; the last release, ${baseline.komp}, kept ${baseline.total.tuning.problemsKept}` : ""}. On the held-out half it kept {held.problemsKept} of {held.problems}
        {baseline ? ` (${baseline.komp}: ${baseline.total["held-out"].problemsKept})` : ""}. Across all {heldout.datasets.length} logs it kept {heldout.total.templatesKept} of {heldout.total.templates} event types in total: rare
        informational ones are the first to be summarised away.
      </p>

      <div className="mt-10 grid grid-cols-[minmax(0,1fr)] gap-4 min-[901px]:grid-cols-2">
        <div className="rounded-2xl border border-rule bg-panel p-4">
          <p className="text-[15px]">Privacy check, {redaction.kinds.length} kinds of data</p>
          <ul className="mt-3 grid grid-cols-1 gap-x-5 min-[561px]:grid-cols-2">
            {redaction.kinds.map((kind) => (
              <li key={kind.name} className="flex justify-between gap-3 border-t border-rule py-2 text-[13.5px]">
                <span className="min-w-0 text-soft">{kind.name}</span>
                <span className={`shrink-0 font-mono text-[12.5px] ${kind.caught < kind.planted ? "text-snow" : "text-dim"}`}>
                  {kind.caught}/{kind.planted}
                </span>
              </li>
            ))}
          </ul>
          {misses.length > 0 && (
            <p className="mt-3 text-[13px] leading-relaxed text-dim">
              Missed on purpose-hard cases: {redaction.misses.map((m) => m.split(": ").slice(1).join(": ").replace("{}", "…")).join("; ")}. Pattern matching cannot know that a word typed as a username was really a password.
            </p>
          )}
        </div>

        <div className="rounded-2xl border border-rule bg-panel p-4">
          <p className="text-[15px]">Robustness</p>
          <ul className="mt-3">
            {[
              [`${fmt(verified.testsPassed)} tests`, "pass before every deploy"],
              ["3,000 random inputs", "broken JSON, binary, 5 MB lines: never a crash"],
              ["fuzzed weekly", "compressor, privacy check and hook, with libFuzzer"],
              [`${Math.round(go.ms)} ms`, `for ${fmt(go.lines)} lines on a GitHub runner`],
              [`${fmt(largest.lines)} lines`, `in ${(largest.ms / 1000).toFixed(1)} s, ${Math.round(largest.memoryMB)} MB peak memory`],
            ].map(([amount, text]) => (
              <li key={text} className="flex flex-col gap-0.5 border-t border-rule py-2 text-[13.5px] sm:flex-row sm:justify-between sm:gap-4">
                <span>{amount}</span>
                <span className="text-dim sm:text-right">{text}</span>
              </li>
            ))}
          </ul>
        </div>
      </div>

      <p className="mt-4 font-mono text-[12px] leading-relaxed text-dim">
        checked {when} · {verified.where} · commit{" "}
        <a href={`${links.github}/commit/${verified.commit}`} className="underline decoration-snow/30 underline-offset-4 hover:text-snow">
          {commit}
        </a>
        {verified.runUrl && (
          <>
            {" · "}
            <a href={verified.runUrl} className="underline decoration-snow/30 underline-offset-4 hover:text-snow">
              see the run
            </a>
          </>
        )}
        {" · "}runner: {runner.system.chip}, {runner.system.cores} cores
      </p>
    </div>
  );
}
