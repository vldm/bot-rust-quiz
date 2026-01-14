use leptos::*;
use leptos_meta::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "ssr")]
pub mod server {
    use crate::quiz::store::SessionStore;
    use leptos_axum::extract;
    use axum::Extension;

    pub async fn get_session_store() -> SessionStore {
        let extension: Extension<SessionStore> = extract().await.unwrap();
        extension.0
    }
}

use crate::quiz::types::{Question, QuestionType};

#[server(GetQuiz, "/api/quiz")]
pub async fn get_random_question(user_id: u64, chat_id: i64) -> Result<Question, ServerFnError> {
    #[cfg(feature = "ssr")]
    {
        get_random_question_ssr(user_id, chat_id).await
    }
}

#[cfg(feature = "ssr")]
async fn get_random_question_ssr(user_id: u64, chat_id: i64) -> Result<Question, ServerFnError> {
    use crate::quiz::store::SessionStore;
    use leptos_axum::extract;
    use axum::Extension;
    use std::sync::Arc;
    use rand::seq::SliceRandom;

    let store = extract::<Extension<SessionStore>>().await?.0;
    let questions = extract::<Extension<Arc<Vec<Question>>>>().await?.0;
    
    // Pick a random question from the loaded list
    // Fallback to error question if empty
    let question: Question = {
        let mut rng = rand::thread_rng();
        match questions.choose(&mut rng) {
            Some(q) => q.clone(),
            None => Question {
                id: "error".to_string(),
                text: "Error: No questions loaded.".to_string(),
                code: String::new(),
                question_type: crate::quiz::types::QuestionType::MultipleChoice {
                    options: vec![],
                    correct_indices: vec![],
                }
            }
        }
    };

    store.start_session(user_id, chat_id, question.clone());
    
    Ok(question)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerificationResult {
    pub success: bool,
    pub message: String,
}

#[server(VerifyAnswer, "/api/verify")]
pub async fn verify_answer(user_id: u64, chat_id: i64, answers: Vec<usize>) -> Result<VerificationResult, ServerFnError> {
    #[cfg(feature = "ssr")]
    {
        verify_answer_ssr(user_id, chat_id, answers).await
    }
}

#[cfg(feature = "ssr")]
async fn verify_answer_ssr(user_id: u64, chat_id: i64, answers: Vec<usize>) -> Result<VerificationResult, ServerFnError> {
    use crate::quiz::types::QuestionType;
    use crate::quiz::store::SessionStore;
    use leptos_axum::extract;
    use axum::Extension;
    use teloxide::prelude::*;
    use teloxide::types::{ChatId, ChatPermissions, UserId};
    
    let store = extract::<Extension<SessionStore>>().await?.0;
    // We also need the BOT. It should be in the layer.
    let bot = extract::<Extension<Bot>>().await?.0;

    if let Some(session) = store.get_session(user_id) {
        let is_correct = match &session.question.question_type {
            QuestionType::LineSelection { correct_lines } => {
                let mut user_ans = answers.clone();
                let mut correct = correct_lines.clone();
                user_ans.sort_unstable();
                correct.sort_unstable();
                user_ans == correct
            }
            QuestionType::MultipleChoice { correct_indices, .. } => {
                let mut user_ans = answers.clone();
                let mut correct = correct_indices.clone();
                user_ans.sort_unstable();
                correct.sort_unstable();
                user_ans == correct
            }
        };

        if is_correct {
            // Debug mode check
            if chat_id == 0 {
                store.remove_session(user_id);
                return Ok(VerificationResult { success: true, message: "Verified (Debug Mode)!".to_string() });
            }

             let user_id_tel = UserId(user_id);
             let chat_id_tel = ChatId(chat_id);
             let permissions = ChatPermissions::all();
            
            match bot.restrict_chat_member(chat_id_tel, user_id_tel, permissions).await {
                Ok(_) => {
                    let _ = bot.send_message(chat_id_tel, format!("User verified!")).await;
                    store.remove_session(user_id);
                    return Ok(VerificationResult { success: true, message: "Verified!".to_string() });
                }
                Err(_e) => {
                    return Ok(VerificationResult { success: true, message: "Verified but failed to unmute.".to_string() });
                }
            }
        } else {
             return Ok(VerificationResult { success: false, message: "Incorrect.".to_string() });
        }
    }
    
    Ok(VerificationResult { success: false, message: "Session expired.".to_string() })
}


#[component]
pub fn App() -> impl IntoView {
    provide_meta_context();

    view! {
        <Stylesheet id="leptos" href="/pkg/bot-rust-quiz.css"/>
        <Link rel="stylesheet" href="https://cdnjs.cloudflare.com/ajax/libs/prism/1.29.0/themes/prism-tomorrow.min.css"/>
        <Script src="https://telegram.org/js/telegram-web-app.js"/>
        <Script src="https://cdnjs.cloudflare.com/ajax/libs/prism/1.29.0/prism.min.js"/>
        <Script src="https://cdnjs.cloudflare.com/ajax/libs/prism/1.29.0/components/prism-rust.min.js"/>
        
        <Router>
            <Routes>
                <Route path="/" view=HomePage/>
                <Route path="/debug" view=DebugPage/>
            </Routes>
        </Router>
    }
}

#[component]
fn HomePage() -> impl IntoView {
    view! { <QuizPage/> }
}

#[component]
fn DebugPage() -> impl IntoView {
    view! {
        <QuizPage debug=true/>
    }
}

#[component]
fn QuizPage(#[prop(optional)] debug: bool) -> impl IntoView {
    let (user_chat, set_user_chat) = create_signal(None::<(u64, i64)>);
    
    // On mount, read query params or init debug
    create_effect(move |_| {
        if debug {
            set_user_chat.set(Some((0, 0)));
            return;
        }

        let location = window().location();
        let search = location.search().unwrap_or_default();
        let params = web_sys::UrlSearchParams::new_with_str(&search).unwrap();
        
        let chat_id = params.get("chat_id").and_then(|s: String| s.parse::<i64>().ok());
        let user_id = params.get("user_id").and_then(|s: String| s.parse::<u64>().ok());
        // In real app, check tg.initDataUnsafe
        
        if let (Some(u), Some(c)) = (user_id, chat_id) {
            set_user_chat.set(Some((u, c)));
        }
    });

    let quiz_resource = create_resource(
        move || user_chat.get(),
        move |params| async move {
            match params {
                Some((u, c)) => get_random_question(u, c).await,
                None => Err(ServerFnError::new("Missing params")),
            }
        }
    );
    
    let verify_action = create_action(move |input: &(u64, i64, Vec<usize>)| {
        let (u, c, ans) = input.clone();
        async move { verify_answer(u, c, ans).await }
    });

    let (selected, set_selected) = create_signal(std::collections::HashSet::new());

    let toggle_selection = move |idx: usize| {
        set_selected.update(|set| {
            if set.contains(&idx) {
                set.remove(&idx);
            } else {
                set.insert(idx);
            }
        });
    };

    view! {
        <div class="container" style="max-width: 600px; margin: 0 auto; padding: 20px; font-family: sans-serif; background: #1e1e1e; color: #fff; min-height: 100vh;">
            <Suspense fallback=move || view! { <p>"Loading Quiz..."</p> }>
                {move || {
                    let resource = quiz_resource.get();
                     // Check if resource is loading or has error due to missing params
                    match resource {
                        Some(Ok(q)) => {
                             // Re-run prism highlighting after render
                             request_animation_frame(move || {
                                 let _ = js_sys::eval("Prism.highlightAll()");
                             });

                             view! {
                                <h2>{q.text.clone()}</h2>
                                <div class="code-block" style="background: #2d2d2d; border-radius: 8px; padding: 10px;">
                                    {render_code_view(q.clone(), selected, toggle_selection)}
                                </div>
                                <button 
                                    style="width: 100%; margin-top: 20px; padding: 12px; background: #40a7e3; border: none; border-radius: 6px; color: white; cursor: pointer;"
                                    on:click=move |_| {
                                        if let Some((u, c)) = user_chat.get() {
                                            let ans: Vec<usize> = selected.get().into_iter().collect();
                                            verify_action.dispatch((u, c, ans));
                                        }
                                    }
                                >
                                    "Verify Answer"
                                </button>
                                {move || verify_action.value().get().map(|res| match res {
                                    Ok(r) => view! { <p style="color: lightgreen">{r.message}</p> },
                                    Err(_) => view! { <p style="color: red">"Error"</p> },
                                })}
                             }.into_view()
                        },
                        // Case: Error (likely missing params) or not yet loaded properly
                        Some(Err(_)) | None => {
                             // Show "Start Debug" button if no user_chat
                             if user_chat.get().is_none() {
                                 view! {
                                     <div style="text-align: center; margin-top: 50px;">
                                         <p>"No Telegram session found."</p>
                                         <p>"Use /debug for local testing."</p>
                                     </div>
                                 }.into_view()
                             } else {
                                  // We have params but still error?
                                  view! { <p>"Error loading quiz."</p> }.into_view()
                             }
                        }
                    }
                }}
            </Suspense>
        </div>
    }
}

fn render_code_view(
    q: Question, 
    selected: ReadSignal<std::collections::HashSet<usize>>, 
    toggle: impl Fn(usize) + Copy + 'static
) -> impl IntoView {
    match q.question_type {
        QuestionType::LineSelection { .. } => {
            let lines: Vec<_> = q.code.lines().enumerate().map(|(i, line)| {
                view! {
                    <div 
                        class="line"
                        style=move || if selected.get().contains(&i) {
                            "display: flex; align-items: flex-start; padding: 0; cursor: pointer; background: rgba(64, 167, 227, 0.3); border-left: 3px solid #40a7e3;"
                        } else {
                            "display: flex; align-items: flex-start; padding: 0; cursor: pointer; border-left: 3px solid transparent;"
                        }
                        on:click=move |_| toggle(i)
                    >
                        <span style="display: block; width: 40px; text-align: right; padding-right: 10px; color: #666; user-select: none; font-family: monospace; line-height: 1.5;">
                            {(i + 1).to_string()}
                        </span>
                        // Dangerous inner HTML for Prism
                        // Ensure pre has no margin and consistent line-height
                        <pre style="margin: 0; padding: 0; flex: 1; overflow-x: auto; line-height: 1.5;">
                            <code class="language-rust" style="white-space: pre;">{line.to_string()}</code>
                        </pre>
                    </div>
                }
            }).collect();
            view! { <div class="code-container" style="display: flex; flex-direction: column;">{lines}</div> }
        },
        QuestionType::MultipleChoice { options, .. } => {
            let opts: Vec<_> = options.into_iter().enumerate().map(|(i, opt)| {
                 view! {
                    <div 
                        style=move || if selected.get().contains(&i) {
                            "padding: 10px; margin: 5px 0; background: #40a7e3; cursor: pointer; border-radius: 4px;"
                        } else {
                            "padding: 10px; margin: 5px 0; background: #2b5278; cursor: pointer; border-radius: 4px;"
                        }
                        on:click=move |_| toggle(i)
                    >
                        {opt}
                    </div>
                 }
            }).collect();
            
            view! {
                <div>
                    <pre><code class="language-rust">{q.code}</code></pre>
                    <div class="options">{opts}</div>
                </div>
            }
        }
    }
}

use leptos_router::*;
