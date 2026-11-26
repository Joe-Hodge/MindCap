use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use std::path::PathBuf;
use tokenizers::Tokenizer;

pub struct SemanticEmbedder {
    session: Session,
    tokenizer: Tokenizer,
}

impl SemanticEmbedder {
    pub fn new(app_data_dir: &PathBuf) -> anyhow::Result<Self> {
        let models_dir = crate::storage::models_dir(app_data_dir);
        let embed_dir = models_dir.join("embeddings");
        let model_path = embed_dir.join("model.onnx");
        let tokenizer_path = embed_dir.join("tokenizer.json");

        if !model_path.exists() || !tokenizer_path.exists() {
            return Err(anyhow::anyhow!(
                "Embedding model or tokenizer not found. Please download all-MiniLM-L6-v2."
            ));
        }

        let tokenizer = Tokenizer::from_file(&tokenizer_path)
            .map_err(|e| anyhow::anyhow!("Failed to load tokenizer: {}", e))?;

        let session = Session::builder()
            .map_err(|e| anyhow::anyhow!("Session build error: {:?}", e))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow::anyhow!("Opt error: {:?}", e))?
            .with_intra_threads(4)
            .map_err(|e| anyhow::anyhow!("Thread error: {:?}", e))?
            .commit_from_file(model_path)
            .map_err(|e| anyhow::anyhow!("Commit error: {:?}", e))?;

        Ok(Self { session, tokenizer })
    }

    pub fn embed(&mut self, text: &str) -> anyhow::Result<Vec<f32>> {
        // Encode text
        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(|e| anyhow::anyhow!("Tokenizer encode failed: {}", e))?;

        let ids: Vec<i64> = encoding.get_ids().iter().map(|&x| x as i64).collect();
        let mask: Vec<i64> = encoding
            .get_attention_mask()
            .iter()
            .map(|&x| x as i64)
            .collect();
        let type_ids: Vec<i64> = encoding.get_type_ids().iter().map(|&x| x as i64).collect();

        let batch_size = 1;
        let seq_len = ids.len();

        // Create ONNX inputs
        let input_ids = Tensor::from_array(([batch_size, seq_len], ids))
            .map_err(|e| anyhow::anyhow!("Tensor error: {:?}", e))?;
        let attention_mask = Tensor::from_array(([batch_size, seq_len], mask))
            .map_err(|e| anyhow::anyhow!("Tensor error: {:?}", e))?;
        let token_type_ids = Tensor::from_array(([batch_size, seq_len], type_ids))
            .map_err(|e| anyhow::anyhow!("Tensor error: {:?}", e))?;

        // Run inference — ort::inputs! returns a Vec directly, not a Result
        let input_values = ort::inputs![
            "input_ids" => input_ids,
            "attention_mask" => attention_mask,
            "token_type_ids" => token_type_ids
        ];
        let outputs = self
            .session
            .run(input_values)
            .map_err(|e| anyhow::anyhow!("Run error: {:?}", e))?;

        // Extract last_hidden_state (usually the first output)
        // try_extract_tensor returns (&Shape, &[T]) where Shape derefs to &[i64]
        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| anyhow::anyhow!("Extract error: {:?}", e))?;

        // Shape is [batch, seq_len, hidden_size]
        if shape.len() != 3 {
            return Err(anyhow::anyhow!(
                "Unexpected embedding shape length: {}",
                shape.len()
            ));
        }

        let hidden_size = shape[2] as usize;

        // Mean pooling over seq_len with attention mask
        let mut pooled = vec![0.0f32; hidden_size];
        let mut sum_mask = 0.0;

        let mask_slice = encoding.get_attention_mask();
        let embeds_slice = data;

        for i in 0..seq_len {
            let m = mask_slice[i] as f32;
            sum_mask += m;
            for j in 0..hidden_size {
                pooled[j] += embeds_slice[i * hidden_size + j] * m;
            }
        }

        if sum_mask > 0.0 {
            for v in pooled.iter_mut() {
                *v /= sum_mask;
            }
        }

        // L2 Normalize
        let norm: f32 = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for v in pooled.iter_mut() {
                *v /= norm;
            }
        }

        Ok(pooled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedder_direct() {
        // We assume test is run from src-tauri
        let app_data_dir = dirs::data_dir()
            .map(|mut p| {
                p.push("MindCap");
                p
            })
            .expect("Failed to get AppData");

        let mut embedder = match SemanticEmbedder::new(&app_data_dir) {
            Ok(e) => e,
            Err(e) => {
                println!("Skipping embedder test: model files missing - {}", e);
                return;
            }
        };

        let result = embedder.embed("This is a test of the semantic embedder.");
        assert!(result.is_ok(), "Embedding failed");

        let vec = result.unwrap();
        assert_eq!(vec.len(), 384, "all-MiniLM-L6-v2 should return 384 dims");

        // Sum of squares should be very close to 1.0 (L2 norm)
        let sum_sq: f32 = vec.iter().map(|v| v * v).sum();
        assert!(
            (sum_sq - 1.0).abs() < 0.001,
            "Embedding should be L2 normalized"
        );
        println!(
            "Embedding generation successful! Dims: {}, L2 Norm: {}",
            vec.len(),
            sum_sq
        );
    }
}
