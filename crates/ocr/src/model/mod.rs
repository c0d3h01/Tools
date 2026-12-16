//! Reading language files: the container, the character set, the recoder and
//! the network.

mod container;
mod network;
mod reader;
mod recoder;
mod unicharset;

#[cfg(test)]
pub(crate) mod writer;

pub use container::{ComponentType, TrainedData, COMPONENT_TYPES};
pub use network::{InputShape, Layer, LstmLayer, Network, NetworkType, WeightMatrix, Weights};
pub use recoder::{CodeSeq, Recoder, TrieNode, MAX_CODE_LEN};
pub use unicharset::{Direction, Unichar, Unicharset};

use crate::error::{corrupt, Error, Result};
use reader::Reader;

/// Largest decompressed language file accepted.
const MAX_FILE: usize = 512 << 20;

/// Training flag: weights are int8 and activations are quantised.
const TF_INT_MODE: i32 = 1;
/// Training flag: characters are spelled with the recoder's code sequences.
const TF_COMPRESS_UNICHARSET: i32 = 64;

/// A loaded language model: the line recognition network, its character set
/// and the codes that spell each character.
#[derive(Debug, Clone)]
pub struct Model {
    network: Network,
    unicharset: Unicharset,
    recoder: Recoder,
    null_char: usize,
    training_flags: i32,
    spec: String,
    version: String,
    config: String,
    input: InputShape,
}

impl Model {
    /// Loads a `.traineddata` file, gzip-compressed (`.traineddata.gz`) or not.
    pub fn load(bytes: &[u8]) -> Result<Model> {
        if bytes.starts_with(&[0x1f, 0x8b]) {
            let opts = tools_flate::InflateOptions {
                max_output: Some(MAX_FILE),
                lenient: false,
            };
            let raw = tools_flate::gzip_decompress_with(bytes, opts)?;
            return Self::from_trained_data(&TrainedData::parse(&raw)?);
        }
        Self::from_trained_data(&TrainedData::parse(bytes)?)
    }

    /// Builds a model from an already split container.
    pub fn from_trained_data(td: &TrainedData<'_>) -> Result<Model> {
        let swap = td.is_byte_swapped();
        let lstm = container::required(td, ComponentType::Lstm, "line recognition network")?;
        let separate = td.component(ComponentType::LstmRecoder).is_some_and(|b| !b.is_empty())
            && td.component(ComponentType::LstmUnicharset).is_some_and(|b| !b.is_empty());
        let mut r = Reader::new(lstm, swap);
        let network = Network::read(&mut r)?;
        let mut inline_set = None;
        if !separate {
            let (set, used) = Unicharset::parse(r.rest())?;
            r.skip(used, "the character set")?;
            inline_set = Some(set);
        }
        let spec = r.string("the network description")?;
        let training_flags = r.i32("the network settings")?;
        let _training_iteration = r.i32("the network settings")?;
        let _sample_iteration = r.i32("the network settings")?;
        let null_char = r.i32("the network settings")?;
        let _adam_beta = r.f32("the network settings")?;
        let _learning_rate = r.f32("the network settings")?;
        let _momentum = r.f32("the network settings")?;
        let recoding = training_flags & TF_COMPRESS_UNICHARSET != 0;
        let (unicharset, recoder) = match inline_set {
            Some(set) => {
                let rec = if recoding {
                    Recoder::parse(r.rest(), swap)?.0
                } else {
                    Recoder::pass_through(set.len())
                };
                (set, rec)
            }
            None => {
                let text = container::required(td, ComponentType::LstmUnicharset, "character set")?;
                let set = Unicharset::parse(text)?.0;
                let rec = if recoding {
                    Recoder::parse(container::required(td, ComponentType::LstmRecoder, "character code table")?, swap)?.0
                } else {
                    Recoder::pass_through(set.len())
                };
                (set, rec)
            }
        };
        let unicharset = unicharset.fix_links();
        if recoding {
            recoder.check_space()?;
        }
        if recoder.len() != unicharset.len() {
            return Err(corrupt("its character code table and character set have different sizes"));
        }
        let input = network
            .input_shape()
            .ok_or_else(|| Error::Unsupported("a network that does not start with an input layer".into()))?;
        if !network.ends_in_softmax() {
            return Err(Error::Unsupported("a network that does not end in a softmax layer".into()));
        }
        if network.no == 0 {
            return Err(corrupt("its network has no outputs"));
        }
        if null_char < 0 || null_char as usize >= network.no {
            return Err(corrupt("its blank output is outside the network's outputs"));
        }
        let text = |t| td.component(t).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        Ok(Model {
            network,
            unicharset,
            recoder,
            null_char: null_char as usize,
            training_flags,
            spec,
            version: td.version(),
            config: text(ComponentType::LangConfig),
            input,
        })
    }

    /// The network.
    pub fn network(&self) -> &Network {
        &self.network
    }

    /// The character set.
    pub fn unicharset(&self) -> &Unicharset {
        &self.unicharset
    }

    /// The character code table.
    pub fn recoder(&self) -> &Recoder {
        &self.recoder
    }

    /// The network output that means "no character here" (the CTC blank).
    pub fn null_char(&self) -> usize {
        self.null_char
    }

    /// Whether activations are quantised to int8 between layers.
    pub fn is_int_mode(&self) -> bool {
        self.training_flags & TF_INT_MODE != 0
    }

    /// Whether characters are spelled with multi-code sequences.
    pub fn is_recoding(&self) -> bool {
        self.training_flags & TF_COMPRESS_UNICHARSET != 0
    }

    /// The training flags stored with the network.
    pub fn training_flags(&self) -> i32 {
        self.training_flags
    }

    /// The network description, such as `[1,36,0,1 Ct3,3,16 Mp3,3 ...]`.
    pub fn network_spec(&self) -> &str {
        &self.spec
    }

    /// The file's version string.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The language settings text (may be empty).
    pub fn config(&self) -> &str {
        &self.config
    }

    /// The input shape the network expects.
    pub fn input_shape(&self) -> InputShape {
        self.input
    }

    /// The line image height fed to the network (the shape's height, or 48
    /// for networks that take any height).
    pub fn input_height(&self) -> usize {
        if self.input.height > 0 {
            self.input.height as usize
        } else {
            48
        }
    }

    /// Number of network outputs per timestep.
    pub fn num_outputs(&self) -> usize {
        self.network.no
    }

    /// Input columns per output timestep.
    pub fn x_scale(&self) -> usize {
        self.network.x_scale().max(1)
    }
}

#[cfg(test)]
pub(crate) mod tests;
