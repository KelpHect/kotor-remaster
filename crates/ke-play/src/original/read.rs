use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_reflect::json::{Json, JsonValue};

use super::run::{Call, Cell, Run, RunKind};
use super::{OriginalRecording, Recorded, Stretch};

/// Reads the lines of a recording. `tools/harness/semantic_from_events.py` describes them.
pub(super) fn read(text: &str) -> Result<OriginalRecording, String> {
    let mut lines = text.lines().map(|line| Json::parse(line).map_err(|error| error.to_string()));
    let header = lines.next().ok_or("an empty recording")??;
    if header.get("kind").and_then(Json::as_text) != Some("header") {
        return Err("the first line isn't the header".to_owned());
    }
    let header = header.get("payload").ok_or("a header that says nothing")?;
    let save = header.get("save").and_then(Json::as_text).map(str::to_owned);
    let before = header.get("before").map_or(&[][..], Json::items).iter().map(|stay| match stay.items() {
        [module, time] => Some((ResRef::new(module.as_text()?)?, number(time)?)),
        _ => None,
    });
    let before = before.collect::<Option<Vec<_>>>().ok_or("the modules before make no sense")?;
    let is_absent = header.get("absent").is_some();
    let mut recording = OriginalRecording { save, before, is_absent, stretches: Vec::new() };
    let mut calls = Vec::new();
    for (index, line) in lines.enumerate() {
        read_line(&line?, &mut calls, &mut recording.stretches)
            .ok_or_else(|| format!("line {} makes no sense", index + 2))?;
    }
    if recording.stretches.is_empty() {
        return Err("the recording doesn't name its module".to_owned());
    }
    Ok(recording)
}

/// Takes in a line after the header. `calls` are those that runs name by their number.
fn read_line(line: &Json<'_>, calls: &mut Vec<Call>, stretches: &mut Vec<Stretch>) -> Option<()> {
    match line.get("kind")?.as_text()? {
        "kotor.action" => {
            let call = line.get("payload")?;
            let cells = |name: &str| Some(call.get(name)?.items().iter().map(cell).collect());
            calls.push(Call {
                action: number(call.get("action")?)?,
                position: number(call.get("at")?)?,
                arguments: cells("args")?,
                answer: cells("answer")?,
            });
        }
        "kotor.module" => stretches.push(Stretch {
            module: ResRef::new(line.get("module")?.as_text()?)?,
            start: number(line.get("ms")?)?,
            end: number(line.get("end")?)?,
            runs: Vec::new(),
        }),
        "kotor.run" => {
            let stretch = stretches.last_mut()?;
            let object = line.get("object").and_then(number).map(ObjectId::new);
            let kind = if object.is_some() { RunKind::Script } else { RunKind::Piece };
            let time = number::<u32>(line.get("ms")?)?.checked_sub(stretch.start)?;
            let mut run = Run::new(kind, object, time);
            run.is_cut = line.get("cut").is_some();
            let call = |index: &Json<'_>| calls.get(number::<usize>(index)?).cloned();
            run.calls = line.get("calls")?.items().iter().map(call).collect::<Option<_>>()?;
            stretch.runs.push(Recorded { length: line.get("length").and_then(number), run });
        }
        _ => return None,
    }
    Some(())
}

fn cell(json: &Json<'_>) -> Cell {
    match &json.value {
        JsonValue::Number(digits) => match digits.parse() {
            Ok(value) => Cell::Int(value),
            Err(_) => digits.parse().map_or(Cell::Hidden, Cell::Float),
        },
        JsonValue::Text(text) => Cell::Text(text.to_string()),
        JsonValue::Object(_) => {
            json.get("object").and_then(number).map_or(Cell::Hidden, |raw| Cell::Object(ObjectId::new(raw)))
        }
        _ => Cell::Hidden,
    }
}

fn number<T: std::str::FromStr>(json: &Json<'_>) -> Option<T> {
    if let JsonValue::Number(digits) = &json.value { digits.parse().ok() } else { None }
}
