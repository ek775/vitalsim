//! Ollama-backed scenario interpretation for the training simulator.
mod controls;

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::physiology::{InputError, Patient};
pub use controls::{
    AutonomicUpdate, BaroreflexSetting, CirculationStateUpdate, EcgSetting, GasExchangeUpdate,
    GasStateUpdate, HemodynamicUpdate, PacingUpdate, RespiratoryUpdate, Scenario,
    StrandParametersUpdate, StrandUpdate, TorsoUpdate, VariabilitySetting,
};

pub const OLLAMA_URL: &str = "https://cachyos-x8664-1.tailb546ea.ts.net/ollama";
pub const OLLAMA_MODEL: &str = "gpt-oss:20b";
const MAX_RESPONSE_BYTES: usize = 65_536;
const MAX_PROMPT_BYTES: usize = 8_192;

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("scenario prompt must contain 1 to 8192 bytes of nonblank text")]
    InvalidPrompt,
    #[error("Ollama request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("invalid Ollama response: {0}")]
    Response(String),
    #[error("invalid scenario JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unknown rhythm: {0}")]
    Rhythm(String),
    #[error(transparent)]
    Simulation(#[from] InputError),
}

pub struct OllamaAgent {
    client: reqwest::Client,
    chat_url: String,
}

impl OllamaAgent {
    pub fn new() -> Result<Self, AgentError> {
        Ok(Self {
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(180))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            chat_url: format!("{OLLAMA_URL}/api/chat"),
        })
    }

    /// Make one bounded structured-output request; validate without mutating state.
    #[tracing::instrument(skip_all, err(level = "WARN"))]
    pub async fn interpret(&self, prompt: &str, patient: &Patient) -> Result<Scenario, AgentError> {
        if prompt.trim().is_empty() || prompt.len() > MAX_PROMPT_BYTES {
            return Err(AgentError::InvalidPrompt);
        }
        let schema = scenario_schema();
        let request = json!({
            "model": OLLAMA_MODEL,
            "stream": false,
            "think": "medium",
            "options": { "temperature": 0, "num_predict": 8192, "num_ctx": 32768 },
            "format": schema,
            "messages": [
                {
                    "role": "system",
                    "content": "Configure a training-simulator patient from the user's description \
                        using the supplied JSON schema. The user does not need to specify changes, \
                        edit commands, exact parameter values, or a difference from the current patient. \
                        Infer reasonable supported inputs from the described patient or scenario, \
                        and briefly explain any assumptions or approximations. \
                        Interpret the user's presented scenario as given, rather than authoring a new \
                        complaint or rewriting the case. Do not label the scenario or complaint as \
                        fictional. Make a best-effort interpretation of the supplied symptoms, \
                        demographics, and severity, and choose supported physiological inputs expected \
                        to produce reasonable vital signs consistent with that presentation. \
                        Make reasonable assumptions for unspecified simulation parameters, not new \
                        symptoms, demographics, or medical history. Missing symptoms do not require \
                        inventing a complaint or rejecting the case. Match severity to the presentation \
                        instead of making every case an emergency. Do not present inferred target \
                        vitals as actual simulator measurements. \
                        Never return an empty, all-null, or explanation-only parameter set, including \
                        for otherwise healthy patients. Always select concrete supported inputs. \
                        EVERY response must include variability with mode='enabled', an explicit \
                        reproducible integer seed, and complete bounded parameters. Never omit \
                        variability, return null, or disable it. Use the supplied gentle default \
                        variability parameters unless the presented case calls for another profile. \
                        Include at least one nonzero standard deviation with non-degenerate bounds \
                        or nonzero respiratory sinus modulation; an all-constant profile is invalid. \
                        Keep variation physiologically plausible and bounded around the intended \
                        baseline targets, including in otherwise normal patients. \
                        Give normal patients plausible individual baseline differences and bounded \
                        physiological variability, tailored to demographics the user actually provides \
                        (such as age, sex, or body size). Treat these as illustrative teaching assumptions, \
                        not a calibrated demographic model or a reason to invent disease. If demographics \
                        are absent, do not invent them; use the supplied gentle default variability \
                        parameters with an explicit reproducible seed. Requested baseline values \
                        remain the centers/targets of the bounded variation, not a reason to omit it. \
                        This is unvalidated educational software, not medical advice. \
                        For training scenarios, symptomatic patients should generally \
                        present with plausible abnormalities consistent with their symptoms unless \
                        the user specifies otherwise, such as normal findings or a subtle presentation. \
                        Use appropriate supported controls rather than automatically retaining a healthy \
                        baseline. This is a teaching default, not a claim that symptomatic real patients \
                        must have abnormal findings or an abnormal ECG. \
                        Benign complaints can coexist with normal vital signs and ECG; preserve normal \
                        findings when they fit the presented case rather than forcing pathology. \
                        If the user describes back pain radiating to the chest, including in female \
                        patients, consider possible cardiac ischemia or acute coronary syndrome. \
                        Acknowledge that possibility in the explanation rather than assuming a benign \
                        or noncardiac cause; symptoms alone do not establish a diagnosis. \
                        Normal sinus rhythm does not exclude acute coronary syndrome, and symptoms \
                        alone do not mandate an abnormal ECG. \
                        All available controls and units are in response_schema and current_configuration: \
                        pacing/conduction, autonomic drive, baroreflex, all respiratory/metabolic inputs, \
                        hemodynamics, gas exchange, initial volumes/gases, ECG tissue/electrodes, \
                        seeded variability, and breath-resolved ventilation. \
                        Null fields preserve existing inputs. Schema keys are structurally required, \
                        not instructions to change values: use null for irrelevant groups/fields. \
                        Parameter groups accept partial updates: include only intended fields and \
                        preserve the rest by omission. Prefer nested groups over compatibility aliases. \
                        Sympathetic/parasympathetic DRIVE belongs in autonomic, not pacing gains. \
                        Only edit pacing.sympathetic_gain or pacing.parasympathetic_gain if the user \
                        explicitly requests changes to GAINS; drive requests never change gains. \
                        Example: 'parasympathetic drive 0.2' means autonomic.parasympathetic = 0.2 \
                        and pacing.parasympathetic_gain = null, not 0.2. \
                        Systemic resistance and stroke volume belong in hemodynamics. \
                        Exchange efficiency and hemoglobin belong in gas_exchange. \
                        Enabling/disabling breath-resolved ventilation requires an explicit boolean \
                        in breath_resolved_ventilation. Mentioning a change in explanation does not \
                        apply it: populate EVERY corresponding control group. \
                        For a rhythm preset alone use rhythm; for custom rates/conduction use pacing. \
                        A selected rhythm preset is applied before individual pacing overrides. \
                        For regional ECG edits use ecg.strand_updates with zero-based index and \
                        parameters containing only the modified fields. Default strands are 0 right atrium, \
                        1 left atrium, 2 septum, 3 apical LV, 4 lateral LV, 5 RV, 6 posterior LV, 7 basal LV. \
                        For sensor noise/baseline-wander/motion artifact on the displayed ECG use \
                        ecg.artifacts with mode='enabled', an explicit reproducible integer seed, and \
                        complete bounded parameters; use mode='disabled' to return to raw voltages. \
                        Artifact severities are illustrative teaching settings (clean/mild/moderate/heavy), \
                        not calibrated device noise statistics, and never change physiology. \
                        Regional action_potential_amplitude_gradient_mv, resting_potential_gradient_mv, \
                        AP duration, recovery, and conduction affect the actual ECG source projection. \
                        For explicitly requested ischemic ST shifts, use signed regional AP amplitude \
                        gradients (distal minus proximal) to create a qualitative plateau/injury-current \
                        pattern; zero gradients give no added injury current. Do not claim a calibrated \
                        infarction model or exact lead-level ST amplitude. Do not invent an arrhythmia \
                        merely to represent ischemia. \
                        Describe gradient values as tissue inputs: projected lead-level ST polarity \
                        depends on geometry, so a positive/negative gradient alone does not guarantee \
                        elevation/depression in a named lead. \
                        Before returning, verify that at least one concrete control is populated, \
                        then cross-check every explicit request \
                        against the populated JSON fields, and ensure the explanation matches the \
                        actual returned values. Honor every explicitly requested supported input. \
                        Never set measured HR, SpO2, BP or ETCO2 directly; they emerge from simulation. \
                        There are no drug or timed-event tools. Return JSON only."
                },
                {
                    "role": "user",
                    "content": json!({
                        "scenario": prompt,
                        "response_schema": schema,
                        "supported_rhythms": crate::physiology::cardiac::Rhythm::ALL
                            .map(crate::physiology::cardiac::Rhythm::name).as_slice(),
                        "current_configuration": controls::current_configuration(patient),
                    }).to_string()
                }
            ]
        });
        tracing::info!(model = OLLAMA_MODEL, "Requesting scenario from Ollama");
        let mut response = self
            .client
            .post(&self.chat_url)
            .json(&request)
            .send()
            .await?
            .error_for_status()?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(AgentError::Response("response exceeds 64 KiB".into()));
            }
            body.extend_from_slice(&chunk);
        }
        let response: ChatResponse = serde_json::from_slice(&body)?;
        if !response.done || response.done_reason.as_deref() == Some("length") {
            return Err(AgentError::Response("generation did not finish".into()));
        }
        if response.message.role != "assistant" {
            return Err(AgentError::Response("expected an assistant message".into()));
        }
        let scenario: Scenario = serde_json::from_str(&response.message.content)?;
        if !scenario.has_parameter_choices() {
            return Err(AgentError::Response(
                "LLM must select at least one concrete scenario parameter".into(),
            ));
        }
        if !scenario
            .variability
            .as_ref()
            .is_some_and(VariabilitySetting::has_variation)
        {
            return Err(AgentError::Response(
                "LLM must enable bounded, seeded variability with nonzero variation".into(),
            ));
        }
        scenario.apply(&mut patient.clone())?;
        let mut parameters = serde_json::to_value(&scenario)?;
        if let Value::Object(fields) = &mut parameters {
            fields.remove("explanation");
        }
        omit_unset_fields(&mut parameters);
        tracing::info!(parameters = %parameters, "LLM scenario parameters selected");
        Ok(scenario)
    }
}

fn omit_unset_fields(value: &mut Value) {
    match value {
        Value::Object(fields) => fields.retain(|_, value| {
            omit_unset_fields(value);
            !value.is_null() && value.as_object().is_none_or(|fields| !fields.is_empty())
        }),
        Value::Array(values) => values.iter_mut().for_each(omit_unset_fields),
        _ => {}
    }
}

#[derive(Deserialize)]
struct ChatResponse {
    message: ChatMessage,
    done: bool,
    done_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

fn scenario_schema() -> Value {
    fn explicit_fields(value: &mut Value) {
        match value {
            Value::Object(object) => {
                if let Some(Value::Object(properties)) = object.get("properties") {
                    // Visit every nullable control during generation instead of ending objects early.
                    object.insert(
                        "required".into(),
                        json!(properties.keys().collect::<Vec<_>>()),
                    );
                }
                for value in object.values_mut() {
                    explicit_fields(value);
                }
            }
            Value::Array(values) => values.iter_mut().for_each(explicit_fields),
            _ => {}
        }
    }
    let mut schema = schemars::schema_for!(Scenario).to_value();
    schema["properties"]["variability"] = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["mode", "seed", "parameters"],
        "properties": {
            "mode": { "type": "string", "const": "enabled" },
            "seed": { "type": "integer", "minimum": 0, "maximum": u64::MAX },
            "parameters": { "$ref": "#/$defs/PatientVariabilityParameters" }
        }
    });
    explicit_fields(&mut schema);
    schema
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
        time::Instant,
    };

    use super::*;
    use crate::physiology::{
        cardiac::Rhythm, scenarios, variability::PatientVariabilityParameters,
    };

    fn variability() -> VariabilitySetting {
        VariabilitySetting::Enabled {
            seed: 42,
            parameters: PatientVariabilityParameters::default(),
        }
    }

    fn scenario() -> Scenario {
        Scenario {
            explanation: "Tachycardia with faster breathing and supplemental oxygen".into(),
            rhythm: Some("Sinus tachycardia".into()),
            respiratory_rate_bpm: Some(24.0),
            tidal_volume_l: None,
            inspired_o2_fraction: Some(0.4),
            variability: Some(variability()),
            ..Scenario::default()
        }
    }

    #[test]
    fn applies_supported_inputs_and_preserves_unchanged_state() {
        let mut patient = scenarios::normal_sinus().unwrap();
        let before = patient.clone();
        scenario().apply(&mut patient).unwrap();
        assert_eq!(
            patient.cardiac().parameters(),
            Rhythm::SinusTachycardia.parameters()
        );
        let breathing = patient.controls().respiratory;
        assert_eq!(breathing.frequency_bpm, 24.0);
        assert_eq!(breathing.inspired_o2_fraction, 0.4);
        assert_eq!(
            breathing.tidal_volume_l,
            before.controls().respiratory.tidal_volume_l
        );
        assert_eq!(patient.output().elapsed, before.output().elapsed);
        assert_eq!(patient.circulation(), before.circulation());
        patient.try_sample().unwrap();
    }

    #[test]
    fn invalid_changes_are_atomic_and_unknown_fields_are_rejected() {
        let before = scenarios::normal_sinus().unwrap();
        for invalid in [
            Scenario {
                inspired_o2_fraction: Some(1.1),
                ..scenario()
            },
            Scenario {
                respiratory_rate_bpm: Some(-1.0),
                ..scenario()
            },
            Scenario {
                tidal_volume_l: Some(0.01),
                ..scenario()
            },
            Scenario {
                respiratory_rate_bpm: Some(f64::INFINITY),
                ..scenario()
            },
            Scenario {
                rhythm: Some("invented rhythm".into()),
                ..scenario()
            },
        ] {
            let mut patient = before.clone();
            assert!(invalid.apply(&mut patient).is_err());
            assert_eq!(patient, before);
        }
        let mut value = serde_json::to_value(scenario()).unwrap();
        value["spo2"] = json!(99);
        assert!(serde_json::from_value::<Scenario>(value).is_err());
    }

    fn mock_response(status: &str, body: String) -> (OllamaAgent, thread::JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let status = status.to_owned();
        let server = thread::spawn(move || {
            let start = Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(start.elapsed() < Duration::from_secs(5), "no request");
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("{error}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut received = Vec::new();
            let (header_end, length) = loop {
                let mut buffer = [0; 4096];
                let count = socket.read(&mut buffer).unwrap();
                assert!(count > 0);
                received.extend_from_slice(&buffer[..count]);
                if let Some(end) = received.windows(4).position(|part| part == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&received[..end]);
                    assert!(header.starts_with("POST /ollama/api/chat HTTP/1.1"));
                    let length = header
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap();
                    break (end + 4, length);
                }
            };
            while received.len() < header_end + length {
                let mut buffer = [0; 4096];
                let count = socket.read(&mut buffer).unwrap();
                assert!(count > 0);
                received.extend_from_slice(&buffer[..count]);
            }
            let request =
                serde_json::from_slice(&received[header_end..header_end + length]).unwrap();
            write!(
                            socket,
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .unwrap();
            request
        });
        (
            OllamaAgent {
                client: reqwest::Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(5))
                    .build()
                    .unwrap(),
                chat_url: format!("http://{address}/ollama/api/chat"),
            },
            server,
        )
    }

    fn chat_response(content: &str) -> Value {
        json!({
            "message": { "role": "assistant", "content": content },
            "done": true,
            "done_reason": "stop"
        })
    }

    #[tokio::test]
    async fn sends_structured_request_and_validates_without_mutation() {
        let response = chat_response(&serde_json::to_string(&scenario()).unwrap());
        let (agent, server) = mock_response("200 OK", response.to_string());
        let patient = scenarios::normal_sinus().unwrap();
        let before = patient.clone();
        let scenario = agent
            .interpret("Sinus tachycardia, RR 24, inspired oxygen 40%", &patient)
            .await
            .unwrap();
        assert_eq!(scenario.respiratory_rate_bpm, Some(24.0));
        assert_eq!(patient, before);
        let request = server.join().unwrap();
        assert_eq!(request["model"], OLLAMA_MODEL);
        assert_eq!(request["stream"], false);
        assert_eq!(request["format"], scenario_schema());
        let context: Value =
            serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(
            context["current_configuration"]["respiratory"]["frequency_bpm"],
            12.0
        );
        assert_eq!(context["response_schema"], scenario_schema());
        assert_eq!(
            context["scenario"],
            "Sinus tachycardia, RR 24, inspired oxygen 40%"
        );
        let mut first = patient.clone();
        let mut replay = patient;
        scenario.apply(&mut first).unwrap();
        scenario.apply(&mut replay).unwrap();
        assert_eq!(
            first.variability_configuration(),
            Some((
                crate::physiology::stochastic::RandomSeed(42),
                PatientVariabilityParameters::default()
            ))
        );
        for _ in 0..200 {
            assert_eq!(first.try_sample().unwrap(), replay.try_sample().unwrap());
        }
    }

    #[tokio::test]
    async fn partial_groups_reach_every_model_without_overwriting_other_inputs() {
        let content = json!({
            "explanation": "Partial settings across the model",
            "rhythm": "Sinus tachycardia",
            "pacing": { "sa_rate_bpm": 105.0 },
            "autonomic": { "sympathetic": 0.6 },
            "hemodynamics": { "stroke_volume_l": 0.05 },
            "respiratory": { "co2_production_mmol_min": 6.0 },
            "gas_exchange": { "exchange_efficiency": 0.8 },
            "ecg": { "strand_updates": [{
                "index": 4,
                "parameters": { "action_potential_amplitude_gradient_mv": -20.0 }
            }] },
            "breath_resolved_ventilation": false,
            "variability": variability()
        });
        let (agent, server) =
            mock_response("200 OK", chat_response(&content.to_string()).to_string());
        let mut patient = scenarios::normal_sinus().unwrap();
        patient.set_breath_resolved_ventilation(true);
        let before = patient.clone();
        let scenario = agent
            .interpret("Custom training scenario", &patient)
            .await
            .unwrap();
        assert_eq!(patient, before);
        scenario.apply(&mut patient).unwrap();
        assert_eq!(
            patient.cardiac().parameters(),
            crate::physiology::cardiac::PacingParameters {
                sa_rate_bpm: 105.0,
                ..Rhythm::SinusTachycardia.parameters()
            }
        );
        assert_eq!(patient.controls().autonomic.sympathetic, 0.6);
        assert_eq!(
            patient.controls().autonomic.parasympathetic,
            before.controls().autonomic.parasympathetic
        );
        assert_eq!(patient.circulation().parameters().stroke_volume_l, 0.05);
        assert_eq!(patient.controls().respiratory.co2_production_mmol_min, 6.0);
        assert_eq!(
            patient.controls().respiratory.frequency_bpm,
            before.controls().respiratory.frequency_bpm
        );
        assert_eq!(patient.respiratory().parameters().exchange_efficiency, 0.8);
        let mut expected = before.ecg().parameters().clone();
        expected.strands[4].action_potential_amplitude_gradient_mv = -20.0;
        assert_eq!(patient.ecg().parameters(), &expected);
        assert!(!patient.respiratory().breath_resolved_ventilation());
        patient.try_sample().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn logs_validated_choices_without_null_fields_or_free_text() {
        use std::sync::{Arc, Mutex};

        struct LogWriter {
            capture: Arc<Mutex<Vec<u8>>>,
            thread: thread::ThreadId,
        }
        impl Write for LogWriter {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if thread::current().id() == self.thread {
                    self.capture.lock().unwrap().extend_from_slice(bytes);
                }
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let content = json!({
            "explanation": "EXPLANATION_NOT_FOR_PARAMETER_LOG",
            "autonomic": { "sympathetic": 0.0, "parasympathetic": null },
            "respiratory": { "frequency_bpm": null },
            "ecg": { "strand_updates": [{
                "index": 0,
                "parameters": { "activation_delay_ms": 5.0, "upstroke_ms": null }
            }] },
            "breath_resolved_ventilation": false,
            "variability": variability()
        });
        let (agent, server) =
            mock_response("200 OK", chat_response(&content.to_string()).to_string());
        let capture = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&capture);
        let capture_thread = thread::current().id();
        let subscriber =
            crate::logging::subscriber("vitalsim::interpreter=info", move || LogWriter {
                capture: Arc::clone(&sink),
                thread: capture_thread,
            })
            .unwrap();
        // A stable dispatcher avoids callsite-cache races; capture only this test's thread.
        tracing::subscriber::set_global_default(subscriber).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(agent.interpret(
                "PROMPT_NOT_FOR_PARAMETER_LOG",
                &scenarios::normal_sinus().unwrap(),
            ))
            .unwrap();
        server.join().unwrap();
        let output = String::from_utf8(capture.lock().unwrap().clone()).unwrap();
        let selected: Vec<_> = output
            .lines()
            .filter(|line| line.contains("LLM scenario parameters selected"))
            .collect();
        assert_eq!(selected.len(), 1, "{output}");
        assert!(selected[0].contains(" INFO ") && selected[0].contains("vitalsim::interpreter:"));
        let parameters: Value =
            serde_json::from_str(selected[0].split_once("parameters=").unwrap().1).unwrap();
        assert_eq!(
            parameters,
            json!({
                "autonomic": { "sympathetic": 0.0 },
                "ecg": { "strand_updates": [{
                    "index": 0, "parameters": { "activation_delay_ms": 5.0 }
                }] },
                "breath_resolved_ventilation": false,
                "variability": variability()
            })
        );
        assert!(!output.contains("EXPLANATION_NOT_FOR_PARAMETER_LOG"));
        assert!(!output.contains("PROMPT_NOT_FOR_PARAMETER_LOG"));
    }

    #[tokio::test]
    async fn surfaces_http_malformed_truncated_and_invalid_scenario_errors() {
        let valid = serde_json::to_string(&scenario()).unwrap();
        let mut truncated = chat_response(&valid);
        truncated["done_reason"] = json!("length");
        let mut incomplete = chat_response(&valid);
        incomplete["done"] = json!(false);
        let mut invalid = scenario();
        invalid.inspired_o2_fraction = Some(2.0);
        for (status, body) in [
            (
                "503 Service Unavailable",
                r#"{"error":"unavailable"}"#.into(),
            ),
            ("200 OK", "not json".into()),
            ("200 OK", chat_response("not json").to_string()),
            ("200 OK", truncated.to_string()),
            ("200 OK", incomplete.to_string()),
            (
                "200 OK",
                chat_response(&serde_json::to_string(&invalid).unwrap()).to_string(),
            ),
            ("200 OK", " ".repeat(MAX_RESPONSE_BYTES + 1)),
        ] {
            let (agent, server) = mock_response(status, body);
            assert!(
                agent
                    .interpret("test scenario", &scenarios::normal_sinus().unwrap())
                    .await
                    .is_err()
            );
            server.join().unwrap();
        }
    }

    #[tokio::test]
    async fn rejects_empty_prompts_and_parameterless_responses() {
        let patient = scenarios::normal_sinus().unwrap();
        let agent = OllamaAgent::new().unwrap();
        for prompt in [" \n".to_string(), "a".repeat(MAX_PROMPT_BYTES + 1)] {
            assert!(matches!(
                agent.interpret(&prompt, &patient).await,
                Err(AgentError::InvalidPrompt)
            ));
        }
        let all_null = serde_json::to_value(Scenario {
            explanation: "The current patient already matches the scenario".into(),
            ..Scenario::default()
        })
        .unwrap();
        for empty in [
            json!({ "explanation": "No parameters selected" }),
            all_null,
            json!({
                "explanation": "Empty nested updates",
                "pacing": { "sa_rate_bpm": null },
                "autonomic": {},
                "respiratory": { "frequency_bpm": null },
                "ecg": { "torso": {}, "strand_updates": [] }
            }),
            json!({
                "explanation": "An index alone is not a parameter choice",
                "ecg": { "strand_updates": [{ "index": 4, "parameters": {} }] }
            }),
        ] {
            let (agent, server) =
                mock_response("200 OK", chat_response(&empty.to_string()).to_string());
            assert!(matches!(
                agent.interpret("A healthy resting adult", &patient).await,
                Err(AgentError::Response(reason)) if reason.contains("at least one concrete")
            ));
            server.join().unwrap();
        }
    }

    #[tokio::test]
    async fn rejects_missing_disabled_and_inactive_variability() {
        let mut constant = PatientVariabilityParameters::default();
        constant.autonomic_balance.standard_deviation = 0.0;
        constant.stroke_volume_factor.standard_deviation = 0.0;
        constant.respiratory_rate_factor.standard_deviation = 0.0;
        constant.tidal_volume_factor.standard_deviation = 0.0;
        constant.respiratory_sinus_arrhythmia = 0.0;
        let mut collapsed = constant;
        collapsed.stroke_volume_factor.standard_deviation = 0.1;
        collapsed.stroke_volume_factor.bounds.min = 1.0;
        collapsed.stroke_volume_factor.bounds.max = 1.0;
        for variability in [
            None,
            Some(VariabilitySetting::Disabled),
            Some(VariabilitySetting::Enabled {
                seed: 42,
                parameters: constant,
            }),
            Some(VariabilitySetting::Enabled {
                seed: 42,
                parameters: collapsed,
            }),
        ] {
            let proposal = Scenario {
                variability,
                ..scenario()
            };
            let (agent, server) = mock_response(
                "200 OK",
                chat_response(&serde_json::to_string(&proposal).unwrap()).to_string(),
            );
            assert!(matches!(
                agent.interpret("A resting training patient", &scenarios::normal_sinus().unwrap()).await,
                Err(AgentError::Response(reason)) if reason.contains("bounded, seeded variability")
            ));
            server.join().unwrap();
        }
    }

    #[tokio::test]
    async fn explicit_zero_and_false_are_concrete_parameter_choices() {
        let mut patient = scenarios::normal_sinus().unwrap();
        patient.set_breath_resolved_ventilation(true);
        for content in [
            json!({
                "explanation": "Explicit zero sympathetic drive",
                "autonomic": { "sympathetic": 0.0 },
                "variability": variability()
            }),
            json!({
                "explanation": "Explicitly disable breath-resolved ventilation",
                "breath_resolved_ventilation": false,
                "variability": variability()
            }),
        ] {
            let (agent, server) =
                mock_response("200 OK", chat_response(&content.to_string()).to_string());
            agent
                .interpret("Use the specified inputs", &patient)
                .await
                .unwrap();
            server.join().unwrap();
        }
    }
}
