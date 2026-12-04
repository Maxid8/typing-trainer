# Analysis notebook

`typing_analysis.ipynb` reads a CSV export of the app with DuckDB, stores it as Parquet
partitioned by day, checks that it reproduces the app's numbers, and adds analyses the
Stats tab does not have: a rolling speed trend, the interval distribution, whether errors
come from rushing, a learning curve, whether drills help, and speed within practice blocks. Design: [docs/design.md](../docs/design.md) section 7.6.

## Setup (Windows)

From the repository root, in PowerShell:

```powershell
cd analysis
py -3.13 -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt
```

Python 3.13 is the tested version. `.venv` is git-ignored.

## Run

1. In the app, open **Stats** and click **Export CSV**. Choose the `analysis\data` folder
   (create it first). Each export goes into its own `typing-trainer-export-<UTC time>` folder.
2. Start Jupyter from the `analysis` folder: `.venv\Scripts\jupyter-lab.exe typing_analysis.ipynb`
3. Run all cells. The notebook uses the newest export in `data\`. To pick another one,
   set `TT_EXPORT` to its folder before starting Jupyter.

Headless run, for example to check that everything still works:

```powershell
.venv\Scripts\jupyter.exe nbconvert --to notebook --execute --output executed.ipynb typing_analysis.ipynb
```

## Export files

| File | One row per | Notes |
|---|---|---|
| `books.csv` | book | Title, author, source, `kind` (`book` or the hidden `drill` book), bundled flag. |
| `passages.csv` | passage | Ids, chapter and position, length. **No text.** |
| `sessions.csv` | saved session | As in the app, plus `local_day`, `sitting_id` and `block_id`. |
| `keystrokes.csv` | keystroke | The app's `v_keystroke_facts` view: intervals, `clean`, `error_type`. |
| `blocks.csv` | practice block | Planned and active time, completed, break skipped. |
| `drills.csv` | drill | When, and from which book (empty: all books). |
| `drill_targets.csv` | drill target | The weak pair or key, its 30-day value and weakness (D21). |
| `drill_sources.csv` | drill sentence | Source passage and character range. **No text.** |
| `manifest.json` | export | Format version (3), the D18 thresholds, row counts, and the app's all-time KPIs of book sessions for the check. |

## Privacy

The exports and the Parquet files stay local (`data/` and `parquet/` are git-ignored).
Keystrokes contain the expected characters, so an export holds the typed text, and the
books can be copyrighted. The notebook prints only aggregates; keep it that way when
committing outputs.
