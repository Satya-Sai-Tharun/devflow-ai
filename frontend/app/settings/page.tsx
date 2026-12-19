import { SignOut } from "../../components/sign-out";
import { Appearance } from "./appearance";
import { Tokens } from "./tokens";

export default function Settings() {
  return (
    <>
      <h1 className="text-2xl font-semibold">Settings</h1>
      <Appearance />
      <Tokens />
      <div className="mt-8">
        <SignOut />
      </div>
    </>
  );
}
