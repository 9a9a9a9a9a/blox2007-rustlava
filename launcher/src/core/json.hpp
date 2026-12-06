#pragma once

#include <cstdint>
#include <map>
#include <string>
#include <vector>

namespace mbx {

// Lightweight dependency-free JSON value for settings.json, state.json, and ClientAppSettings.json.
class JsonValue {
public:
    enum class Type { Null, Bool, Int, Double, String, Array, Object };

    JsonValue() : type_(Type::Null) {}
    explicit JsonValue(bool b) : type_(Type::Bool), bool_val_(b) {}
    explicit JsonValue(int64_t i) : type_(Type::Int), int_val_(i) {}
    explicit JsonValue(int i) : type_(Type::Int), int_val_(i) {}
    explicit JsonValue(double d) : type_(Type::Double), double_val_(d) {}
    explicit JsonValue(std::string s) : type_(Type::String), str_val_(std::move(s)) {}
    explicit JsonValue(const char* s) : type_(Type::String), str_val_(s ? s : "") {}

    static JsonValue object() { JsonValue v; v.type_ = Type::Object; return v; }
    static JsonValue array() { JsonValue v; v.type_ = Type::Array; return v; }

    Type type() const { return type_; }
    bool is_null() const { return type_ == Type::Null; }
    bool is_bool() const { return type_ == Type::Bool; }
    bool is_number() const { return type_ == Type::Int || type_ == Type::Double; }
    bool is_string() const { return type_ == Type::String; }
    bool is_array() const { return type_ == Type::Array; }
    bool is_object() const { return type_ == Type::Object; }

    bool as_bool(bool def = false) const { return type_ == Type::Bool ? bool_val_ : def; }
    int64_t as_int(int64_t def = 0) const {
        if (type_ == Type::Int) return int_val_;
        if (type_ == Type::Double) return static_cast<int64_t>(double_val_);
        return def;
    }
    double as_double(double def = 0.0) const {
        if (type_ == Type::Double) return double_val_;
        if (type_ == Type::Int) return static_cast<double>(int_val_);
        return def;
    }
    const std::string& as_string() const { return str_val_; }
    std::string as_string_or(const std::string& def) const { return type_ == Type::String ? str_val_ : def; }

    const std::vector<JsonValue>& as_array() const { return arr_val_; }
    std::vector<JsonValue>& as_array() { return arr_val_; }

    const std::map<std::string, JsonValue>& as_object() const { return obj_val_; }
    std::map<std::string, JsonValue>& as_object() { return obj_val_; }

    bool has(const std::string& key) const {
        return type_ == Type::Object && obj_val_.find(key) != obj_val_.end();
    }
    const JsonValue& get(const std::string& key) const;
    JsonValue& operator[](const std::string& key) {
        if (type_ != Type::Object) type_ = Type::Object;
        return obj_val_[key];
    }
    void push_back(JsonValue v) {
        if (type_ != Type::Array) type_ = Type::Array;
        arr_val_.push_back(std::move(v));
    }

    std::string dump(int indent = 2) const;
    static bool parse(const std::string& input, JsonValue& out, std::string& out_error);

private:
    void dump_impl(std::string& out, int indent, int depth) const;

    Type type_;
    bool bool_val_ = false;
    int64_t int_val_ = 0;
    double double_val_ = 0.0;
    std::string str_val_;
    std::vector<JsonValue> arr_val_;
    std::map<std::string, JsonValue> obj_val_;
};

} // namespace mbx
