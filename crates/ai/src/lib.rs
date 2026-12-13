#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = r#"{
        "classes": ["ok", "incomplete", "pore"],
        "weights": [
            [0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 1.5, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]
        ],
        "bias": [0.0, 0.0, 0.0]
    }"#;

    #[test]
    fn loads_and_predicts_argmax() {
        let c = Classifier::load(W).unwrap();
        let (cls, _) = c.predict(&[0.0; 8]); // all scores 0 => "ok"
        assert_eq!(cls, "ok");
        let (cls, _) = c.predict(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]); // incomplete
        assert_eq!(cls, "incomplete");
        let (cls, _) = c.predict(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0]); // pore
        assert_eq!(cls, "pore");
    }

    #[test]
    fn rejects_bad_json() {
        assert!(Classifier::load("not json").is_err());
    }

    #[test]
    fn class_index_maps() {
        let c = Classifier::load(W).unwrap();
        assert_eq!(c.class_index("incomplete"), 1);
        assert_eq!(c.class_index("pore"), 2);
        assert_eq!(c.class_index("nope"), 0); // defaults to 0
    }
    #[test]
    fn temperature_softens_confidence_without_changing_argmax() {
        let c = Classifier::load(W).unwrap();
        let f = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        let (cls1, conf1) = c.predict(&f);
        let (cls2, probs2) = c.predict_probs(&f, 2.0);
        let conf2 = probs2[usize::from(c.class_index(&cls2))];
        assert_eq!(cls1, "incomplete");
        assert_eq!(cls2, "incomplete");
        assert!(conf2 < conf1, "temperature 2 must soften confidence");
        assert!((probs2.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
}

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct Model {
    pub classes: Vec<String>,
    pub weights: Vec<Vec<f32>>, // classes x features
    pub bias: Vec<f32>,
}

pub struct Classifier {
    m: Model,
}

impl Classifier {
    pub fn load(json: &str) -> Result<Self, serde_json::Error> {
        Ok(Classifier {
            m: serde_json::from_str(json)?,
        })
    }

    /// Multinomial logistic (softmax) prediction over the feature vector.
    pub fn predict(&self, f: &[f32]) -> (String, f32) {
        let (class, probs) = self.predict_probs(f, 1.0);
        let idx = usize::from(self.class_index(&class));
        (class, probs[idx])
    }

    /// Softmax probabilities with a temperature scale. `t > 1` softens the
    /// distribution; `t < 1` sharpens it. This is calibration on synthetic
    /// data only, not a measured confidence calibration.
    pub fn predict_probs(&self, f: &[f32], temperature: f32) -> (String, Vec<f32>) {
        assert!(
            temperature > 0.0 && temperature.is_finite(),
            "temperature must be finite and positive"
        );
        let n = self.m.classes.len();
        let mut scores = vec![0.0f32; n];
        for (c, s) in scores.iter_mut().enumerate() {
            let mut acc = self.m.bias[c];
            for (j, &wv) in self.m.weights[c].iter().enumerate() {
                acc += wv * f.get(j).copied().unwrap_or(0.0);
            }
            *s = acc / temperature;
        }
        let mut smax = f32::MIN;
        for s in &scores {
            smax = smax.max(*s);
        }
        let mut denom = 0.0;
        for s in &scores {
            denom += (s - smax).exp();
        }
        let mut probs = vec![0.0f32; n];
        let mut best = 0;
        for (i, s) in scores.iter().enumerate() {
            probs[i] = (s - smax).exp() / denom;
            if s > &scores[best] {
                best = i;
            }
        }
        (self.m.classes[best].clone(), probs)
    }

    pub fn class_index(&self, name: &str) -> u8 {
        self.m.classes.iter().position(|c| c == name).unwrap_or(0) as u8
    }
}
