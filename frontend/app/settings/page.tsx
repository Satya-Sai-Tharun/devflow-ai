import { SignOut } from "../../components/sign-out";
import { Appearance } from "./appearance";
import { WebTokens } from "./web-tokens";

export default function Settings() {
  return (
    <>
      <h1 className="text-2xl font-semibold">Settings</h1>
      <Appearance />
      <WebTokens />
      <div className="mt-8">
        <SignOut />
      </div>
    </>
  );
}
