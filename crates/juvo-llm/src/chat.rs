//! Turns a request into the exact prompt format a model was trained on, by
//! rendering the chat template stored in the model file.

use minijinja::{context, Environment, Error, ErrorKind};

fn render(template: &str, messages: &[(&str, &str)]) -> Result<String, Error> {
    let mut env = Environment::new();
    // Same whitespace rules and string methods as the templates are written for.
    env.set_trim_blocks(true);
    env.set_lstrip_blocks(true);
    env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    env.add_function("raise_exception", |msg: String| -> Result<String, Error> {
        Err(Error::new(ErrorKind::InvalidOperation, msg))
    });
    env.add_template("chat", template)?;
    let messages: Vec<_> = messages
        .iter()
        .map(|(role, content)| context! { role, content })
        .collect();
    env.get_template("chat")?.render(context! {
        messages,
        add_generation_prompt => true,
        // Juvo needs the first action fast, so thinking out loud is off.
        enable_thinking => false,
        // The tokenizer adds the start token itself.
        bos_token => "",
        eos_token => "",
    })
}

/// The prompt for one system text and one user text. `None` when the
/// template cannot be used.
pub fn prompt(template: &str, system: &str, user: &str) -> Option<String> {
    if system.is_empty() {
        return render(template, &[("user", user)]).ok();
    }
    render(template, &[("system", system), ("user", user)])
        // Some models have no system role: put the instructions first instead.
        .or_else(|_| render(template, &[("user", &format!("{system}\n\n{user}"))]))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const THINKING: &str = "{%- for m in messages %}
    {{- '<|im_start|>' + m.role + '\\n' + m.content.strip() + '<|im_end|>\\n' }}
{%- endfor %}
{%- if add_generation_prompt %}
    {{- '<|im_start|>assistant\\n' }}
    {%- if enable_thinking is defined and enable_thinking is false %}
        {{- '<think>\\n\\n</think>\\n\\n' }}
    {%- endif %}
{%- endif %}";

    #[test]
    fn renders_the_models_own_format_without_thinking() {
        assert_eq!(
            prompt(THINKING, "Be brief.", " Hi ").unwrap(),
            "<|im_start|>system\nBe brief.<|im_end|>\n<|im_start|>user\nHi<|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
        assert!(!prompt(THINKING, "", "Hi").unwrap().contains("system"));
    }

    #[test]
    fn models_without_a_system_role_still_get_the_instructions() {
        let template = "{% for m in messages %}{% if m['role'] == 'system' %}\
            {{ raise_exception('no system role') }}{% endif %}[{{ m['content'] }}]{% endfor %}";
        assert_eq!(
            prompt(template, "Be brief.", "Hi").unwrap(),
            "[Be brief.\n\nHi]"
        );
    }

    #[test]
    fn screen_text_cannot_act_as_a_template() {
        let out = prompt(THINKING, "", "{{ messages }} {% raw %}").unwrap();
        assert!(out.contains("{{ messages }} {% raw %}"));
    }

    #[test]
    fn unusable_templates_are_reported() {
        assert_eq!(prompt("{% for %}", "a", "b"), None);
    }
}
