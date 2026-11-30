import React from "react";
import SelectComponent, {
  components,
  type ClearIndicatorProps,
  type DropdownIndicatorProps,
} from "react-select";
import { ArrowDown01Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
import { Icon } from "./Icon";
import CreatableSelect from "react-select/creatable";
import type {
  ActionMeta,
  Props as ReactSelectProps,
  SingleValue,
  StylesConfig,
} from "react-select";

export type SelectOption = {
  value: string;
  label: string;
  isDisabled?: boolean;
};

type BaseProps = {
  value: string | null;
  options: SelectOption[];
  placeholder?: string;
  disabled?: boolean;
  isLoading?: boolean;
  isClearable?: boolean;
  onChange: (value: string | null, action: ActionMeta<SelectOption>) => void;
  onBlur?: () => void;
  className?: string;
  formatCreateLabel?: (input: string) => string;
};

type CreatableProps = {
  isCreatable: true;
  onCreateOption: (value: string) => void;
};

type NonCreatableProps = {
  isCreatable?: false;
  onCreateOption?: never;
};

export type SelectProps = BaseProps & (CreatableProps | NonCreatableProps);

// The same field as the rest of the app: a grey fill, no border, and a
// green ring while focused.
const baseBackground = "var(--color-field)";
const hoverBackground = "var(--color-line)";
const chosenBackground = "var(--color-mint)";

const selectStyles: StylesConfig<SelectOption, false> = {
  control: (base, state) => ({
    ...base,
    minHeight: 34,
    borderRadius: 10,
    border: "none",
    boxShadow: state.isFocused ? "0 0 0 1.5px var(--color-primary)" : "none",
    backgroundColor: state.isFocused ? "var(--color-card)" : baseBackground,
    fontSize: 13,
    color: "var(--color-text)",
    transition: "background-color 150ms ease, box-shadow 150ms ease",
    ":hover": {
      backgroundColor: state.isFocused ? "var(--color-card)" : hoverBackground,
    },
  }),
  valueContainer: (base) => ({
    ...base,
    paddingInline: 10,
    paddingBlock: 2,
  }),
  input: (base) => ({
    ...base,
    color: "var(--color-text)",
  }),
  singleValue: (base) => ({
    ...base,
    color: "var(--color-text)",
  }),
  indicatorSeparator: () => ({ display: "none" }),
  dropdownIndicator: (base) => ({
    ...base,
    padding: 6,
    color: "var(--color-ink-2)",
    ":hover": {
      color: "var(--color-text)",
    },
  }),
  clearIndicator: (base) => ({
    ...base,
    padding: 6,
    color: "var(--color-ink-3)",
    ":hover": {
      color: "var(--color-text)",
    },
  }),
  menu: (provided) => ({
    ...provided,
    zIndex: 30,
    backgroundColor: "var(--color-card)",
    color: "var(--color-text)",
    borderRadius: 14,
    boxShadow: "var(--shadow-float)",
    overflow: "hidden",
  }),
  menuList: (base) => ({
    ...base,
    padding: 6,
  }),
  option: (base, state) => ({
    ...base,
    backgroundColor: state.isSelected
      ? chosenBackground
      : state.isFocused
        ? "var(--color-field)"
        : "transparent",
    color: state.isSelected ? "var(--color-mint-ink)" : "var(--color-text)",
    borderRadius: 9,
    fontSize: 13,
    ":active": { backgroundColor: chosenBackground },
    cursor: state.isDisabled ? "not-allowed" : base.cursor,
    opacity: state.isDisabled ? 0.5 : 1,
  }),
  placeholder: (base) => ({
    ...base,
    color: "var(--color-ink-3)",
  }),
};

// The app's own chevron and cross instead of react-select's.
const DropdownIndicator = (
  props: DropdownIndicatorProps<SelectOption, false>,
) => (
  <components.DropdownIndicator {...props}>
    <Icon icon={ArrowDown01Icon} size={15} strokeWidth={1.8} />
  </components.DropdownIndicator>
);

const ClearIndicator = (props: ClearIndicatorProps<SelectOption, false>) => (
  <components.ClearIndicator {...props}>
    <Icon icon={Cancel01Icon} size={13} strokeWidth={2} />
  </components.ClearIndicator>
);

export const Select: React.FC<SelectProps> = React.memo(
  ({
    value,
    options,
    placeholder,
    disabled,
    isLoading,
    isClearable = true,
    onChange,
    onBlur,
    className = "",
    isCreatable,
    formatCreateLabel,
    onCreateOption,
  }) => {
    const selectValue = React.useMemo(() => {
      if (!value) return null;
      const existing = options.find((option) => option.value === value);
      if (existing) return existing;
      return { value, label: value, isDisabled: false };
    }, [value, options]);

    const handleChange = (
      option: SingleValue<SelectOption>,
      action: ActionMeta<SelectOption>,
    ) => {
      onChange(option?.value ?? null, action);
    };

    const sharedProps: Partial<ReactSelectProps<SelectOption, false>> = {
      className,
      classNamePrefix: "app-select",
      value: selectValue,
      options,
      onChange: handleChange,
      placeholder,
      isDisabled: disabled,
      isLoading,
      onBlur,
      isClearable,
      styles: selectStyles,
      components: { DropdownIndicator, ClearIndicator },
    };

    if (isCreatable) {
      return (
        <CreatableSelect<SelectOption, false>
          {...sharedProps}
          onCreateOption={onCreateOption}
          formatCreateLabel={formatCreateLabel}
        />
      );
    }

    return <SelectComponent<SelectOption, false> {...sharedProps} />;
  },
);

Select.displayName = "Select";
